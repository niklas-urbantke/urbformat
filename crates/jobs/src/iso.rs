// SPDX-License-Identifier: GPL-3.0-or-later
//! ISO mode: creates a partition with a FAT32 or NTFS file system and copies
//! the files of the ISO onto it. Unlike DD mode the stick stays writable and
//! usable as a normal drive, and it also works for ISOs without a partition
//! table of their own. Windows ISOs and ISOs with files over 4 GB go onto
//! NTFS, with UEFI:NTFS on a small partition behind it for UEFI boot.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use urbformat_core::aligned::{AlignedDevice, DEFAULT_BLOCK};
use urbformat_core::filesystem::{
    ExfatReader, ExfatWriter, FAT32_MAX_FILE_SIZE, Fat32Writer, FatReader, NtfsReader, ExtVersion, format_ext, is_ext, NtfsWriter, PartitionSlice, TreeReader, TreeWriter,
};
use urbformat_core::iso9660::{Entry, IsoReader, Tree};
use urbformat_core::partition::{Layout, MbrCode, PartitionScheme, PartitionSpec, PartitionType, Placement};
use urbformat_core::windows::unattend::{self, Architecture, WindowsOptions};
use urbformat_core::{grub2, secureboot, syslinux, windows};
use urbformat_core::progress::{CancelToken, Progress};

use crate::bios::{self, BiosBoot};
use crate::file_system::FileSystem;
use crate::persistence::{self, Persistence};
use crate::syncing::SyncingFile;
use crate::target::{self, Target};
use crate::error::During;
use crate::{JobError, JobProgress, Phase, Result};

/// Boot configuration files larger than this are not searched for the label.
const MAX_CONFIG_SIZE: u64 = 256 * 1024;
/// Rough room for FAT tables and cluster slack on top of the file sizes.
const OVERHEAD_PERCENT: u64 = 3;
/// NTFS needs room for $LogFile (up to 64 MiB), the MFT and the other system files.
const NTFS_OVERHEAD: u64 = 80 * 1024 * 1024;
/// NTFS labels are limited to 32 characters.
/// Smallest persistence partition; casper needs room for a usable overlay.
const MIN_PERSISTENCE: u64 = 256 * 1024 * 1024;
const UEFI_LOADERS: [&str; 4] = ["EFI/BOOT/BOOTX64.EFI", "EFI/BOOT/BOOTIA32.EFI", "EFI/BOOT/BOOTAA64.EFI", "EFI/BOOT/BOOTRISCV64.EFI"];

/// NTFS for Windows media and for files FAT32 cannot hold, FAT32 otherwise.
/// FAT32 is the default because every firmware starts from it directly.
pub fn choose_file_system(tree: &Tree) -> FileSystem {
    let too_large = tree.entries.iter().any(|e| !e.is_dir && e.size > FAT32_MAX_FILE_SIZE);
    if too_large || windows::detect(tree).is_some() { FileSystem::Ntfs } else { FileSystem::Fat32 }
}

#[derive(Debug, Clone)]
pub struct IsoJob {
    pub image: PathBuf,
    pub target: Target,
    pub scheme: PartitionScheme,
    /// Chosen from the ISO if `None`, see `choose_file_system`.
    pub file_system: Option<FileSystem>,
    /// Volume label, the label of the ISO if `None`.
    pub label: Option<String>,
    pub verify: bool,
    pub include_fixed: bool,
    /// Size of the image file to create when the target is a file.
    pub file_size: Option<u64>,
    /// Choices for Windows Setup, only used for Windows media.
    pub windows: WindowsOptions,
    /// Size of a persistence partition for Linux live systems, none if `None`.
    pub persistence: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct IsoReport {
    /// Bytes of file contents copied.
    pub written: u64,
    pub label: String,
    pub file_system: Option<FileSystem>,
    /// Kind of the persistence partition, if one was created.
    pub persistence: Option<Persistence>,
    /// Whether the ISO contains a UEFI boot loader.
    pub uefi_bootable: bool,
    /// Why the stick does not boot via BIOS, `None` if it does.
    pub bios_unsupported: Option<String>,
    pub skipped_symlinks: Vec<String>,
    /// Boot configuration files in which the label was adjusted.
    pub patched_files: Vec<String>,
    /// Whether an answer file for Windows Setup was written.
    pub answer_file: bool,
}

/// How a stick written in ISO mode from this image will boot.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IsoBootSupport {
    /// File system the stick gets unless the user picks another.
    pub file_system: FileSystem,
    /// Windows installation medium, gets NTFS with UEFI:NTFS.
    pub windows: bool,
    /// A file is larger than 4 GB, FAT32 is not possible.
    pub requires_ntfs: bool,
    pub uefi: bool,
    /// Why BIOS boot is not possible, `None` if it is.
    pub bios_unsupported: Option<String>,
    /// BIOS boot for each file system of ISO mode, for a choice other
    /// than the proposed one.
    pub bios_by_file_system: Vec<BiosOption>,
    /// UEFI boot loaders that Secure Boot refuses (DBX or SBAT).
    pub revoked_loaders: Vec<RevokedLoader>,
    /// Whether and how the live system keeps changes on a second partition.
    pub persistence: Option<Persistence>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosOption {
    pub file_system: FileSystem,
    /// Why BIOS boot is not possible on this file system, `None` if it is.
    pub unsupported: Option<String>,
    /// BIOS boot works only with the MBR partition scheme (GRUB).
    pub needs_mbr: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RevokedLoader {
    pub path: String,
    pub reason: String,
}

/// EFI binaries larger than this are no boot loaders; Rufus uses the same limit.
const MAX_LOADER_SIZE: u64 = 64 * 1024 * 1024;

/// Checks every .efi file of the ISO against the Secure Boot revocation lists.
fn revoked_loaders<R: Read + Seek>(iso: &mut IsoReader<R>, tree: &Tree) -> Result<Vec<RevokedLoader>> {
    let mut revoked = Vec::new();
    for entry in &tree.entries {
        let is_efi = entry.path.last().is_some_and(|name| name.to_ascii_lowercase().ends_with(".efi"));
        if entry.is_dir || !is_efi || entry.size > MAX_LOADER_SIZE {
            continue;
        }
        if let Some(reason) = secureboot::check(&iso.read_file(entry)?) {
            revoked.push(RevokedLoader { path: entry.path_string(), reason: reason.to_string() });
        }
    }
    Ok(revoked)
}

/// Looks into the ISO before writing, e.g. for the interface.
pub fn iso_boot_support(image: &std::path::Path) -> Result<IsoBootSupport> {
    let mut iso = IsoReader::open(BufReader::new(File::open(image)?))?;
    let tree = iso.tree()?;
    let file_system = choose_file_system(&tree);
    let bios_unsupported = bios::plan(&mut iso, &tree, file_system)?.reason();
    let mut bios_by_file_system = Vec::new();
    for candidate in [FileSystem::Fat32, FileSystem::Ntfs, FileSystem::Exfat] {
        let plan = bios::plan(&mut iso, &tree, candidate)?;
        bios_by_file_system.push(BiosOption { file_system: candidate, needs_mbr: plan.needs_mbr(), unsupported: plan.reason() });
    }
    let revoked_loaders = revoked_loaders(&mut iso, &tree)?;
    Ok(IsoBootSupport {
        file_system,
        windows: windows::detect(&tree).is_some(),
        requires_ntfs: tree.entries.iter().any(|e| !e.is_dir && e.size > FAT32_MAX_FILE_SIZE),
        uefi: has_uefi_loader(&tree),
        bios_unsupported,
        bios_by_file_system,
        revoked_loaders,
        persistence: Persistence::detect(&tree),
    })
}

fn has_uefi_loader(tree: &Tree) -> bool {
    UEFI_LOADERS.iter().any(|path| tree.find(path).is_some())
}

/// Partitions of the stick: the data partition, on NTFS and exFAT plus
/// UEFI:NTFS behind it (it starts both), on FAT32 optionally the
/// persistence partition behind it.
fn partition_specs(file_system: FileSystem, label: &str, persistence: Option<(Persistence, u64)>) -> Vec<PartitionSpec> {
    match file_system {
        FileSystem::Fat32 => {
            let mut specs = vec![PartitionSpec { kind: PartitionType::Fat32, size: None, name: label.to_string() }];
            if let Some((kind, size)) = persistence {
                specs.push(PartitionSpec { kind: PartitionType::Linux, size: Some(size), name: kind.label().to_string() });
            }
            specs
        }
        FileSystem::Ntfs | FileSystem::Exfat => vec![
            PartitionSpec { kind: file_system.partition_type(), size: None, name: label.to_string() },
            PartitionSpec {
                kind: PartitionType::EfiSystem,
                size: Some(windows::UEFI_NTFS_IMAGE.len() as u64),
                name: windows::UEFI_NTFS_LABEL.to_string(),
            },
        ],        FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => unreachable!("run_iso refuses ext"),
    }
}

/// GRUB's core.img goes into the gap between MBR and first partition.
fn write_grub_core<W: Write + Seek>(device: &mut W, core: &[u8], partition_offset: u64, sector_size: u64) -> Result<()> {
    if sector_size + core.len() as u64 > partition_offset {
        return Err(JobError::Refused("there is no room for GRUB's core.img in front of the first partition".into()));
    }
    device.seek(SeekFrom::Start(sector_size))?;
    device.write_all(core)?;
    Ok(())
}

/// Copies the ISO tree onto a volume, with the patched configuration files.
#[allow(clippy::too_many_arguments)]
fn copy_tree<R: Read + Seek>(
    iso: &mut IsoReader<R>,
    tree: &Tree,
    patches: &HashMap<String, Vec<u8>>,
    bios_boot: &BiosBoot,
    volume: &mut dyn TreeWriter,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(JobProgress),
) -> Result<()> {
    let total = tree.total_file_size();
    let mut done = 0;
    on_progress(JobProgress::new(Phase::Writing, Progress { done, total: Some(total) }));
    for entry in &tree.entries {
        cancel.check()?;
        if bios_boot.replaces(entry) {
            continue;
        }
        if entry.is_dir {
            volume.create_dir(&entry.path)?;
            continue;
        }
        let patched = patches.get(&entry.path_string());
        let size = patched.map_or(entry.size, |contents| contents.len() as u64);
        volume.write_file(&entry.path, size, &mut |output| {
            match patched {
                Some(contents) => output.write_all(contents)?,
                None => iso.copy_file(entry, output, cancel, &mut |chunk| {
                    done += chunk;
                    on_progress(JobProgress::new(Phase::Writing, Progress { done, total: Some(total) }));
                })?,
            }
            Ok(())
        })?;
        if patched.is_some() {
            done += entry.size;
        }
    }
    Ok(())
}

pub fn run_iso(job: &IsoJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<IsoReport> {
    on_progress(JobProgress { phase: Phase::Preparing, done: 0, total: None });
    let mut iso = IsoReader::open(BufReader::new(File::open(&job.image)?))?;
    let tree = iso.tree()?;
    let file_system = job.file_system.unwrap_or_else(|| choose_file_system(&tree));
    if file_system.ext_version().is_some() {
        return Err(JobError::Refused(format!("ISO mode copies onto FAT32, NTFS or exFAT, not onto {file_system}")));
    }
    if file_system == FileSystem::Fat32 {
        if let Some(big) = tree.entries.iter().find(|e| !e.is_dir && e.size > FAT32_MAX_FILE_SIZE) {
            return Err(JobError::Refused(format!("{} is larger than 4 GB and does not fit on FAT32, use NTFS", big.path_string())));
        }
    }
    let iso_label = iso.volume_label().to_string();
    let wanted_label = job.label.as_deref().unwrap_or(&iso_label);
    let label = file_system.label(wanted_label);
    let mut patches = label_patches(&mut iso, &tree, &iso_label, &label)?;
    let persistence = match job.persistence.filter(|size| *size > 0) {
        Some(size) => {
            let kind = Persistence::detect(&tree).ok_or_else(|| JobError::Refused("this ISO does not support persistence".into()))?;
            if file_system != FileSystem::Fat32 {
                return Err(JobError::Refused("persistence needs FAT32 for the data partition".into()));
            }
            if size < MIN_PERSISTENCE {
                return Err(JobError::Refused("the persistence partition needs at least 256 MB".into()));
            }
            persistence::add_kernel_option(&mut iso, &tree, kind, &mut patches)?;
            Some((kind, size))
        }
        None => None,
    };
    let mut bios_boot = bios::plan(&mut iso, &tree, file_system)?;
    if bios_boot.needs_mbr() && job.scheme == PartitionScheme::Gpt {
        bios_boot = BiosBoot::Unsupported("GRUB needs the MBR partition scheme for BIOS boot".into());
    }
    let answer_file = match windows::detect(&tree) {
        Some(_) => unattend::answer_file(&job.windows, windows::architecture(&tree).unwrap_or(Architecture::Amd64))?,
        None => None,
    };
    // Eine Antwortdatei des ISOs wird ersetzt, sonst kommt die eigene dazu.
    let answer_path = vec![unattend::FILE_NAME.to_string()];
    let extra_answer_file = match (&answer_file, tree.find(unattend::FILE_NAME)) {
        (Some(contents), Some(existing)) => {
            patches.insert(existing.path_string(), contents.clone().into_bytes());
            None
        }
        (Some(contents), None) => Some(contents.clone()),
        (None, _) => None,
    };

    let opened = target::open(&job.target, job.include_fixed, false)?;
    let mut file = opened.file;
    let capacity = match (opened.capacity, job.file_size) {
        (Some(capacity), _) => capacity,
        (None, Some(size)) => {
            file.set_len(size)?;
            size
        }
        (None, None) => return Err(JobError::Refused("the size of the image file to create is missing".into())),
    };
    let total = tree.total_file_size();
    let mut needed = total * (100 + OVERHEAD_PERCENT) / 100 + 2 * 1024 * 1024;
    if file_system != FileSystem::Fat32 {
        needed += windows::UEFI_NTFS_IMAGE.len() as u64;
    }
    if file_system == FileSystem::Ntfs {
        needed += NTFS_OVERHEAD + tree.entries.len() as u64 * 1024;
    }
    if let Some((_, size)) = persistence {
        needed += size;
    }
    if needed > capacity {
        return Err(urbformat_core::Error::TargetTooSmall { needed, available: capacity }.into());
    }
    cancel.check()?;

    on_progress(JobProgress { phase: Phase::Formatting, done: 0, total: None });
    let sector_size = u64::from(opened.sector_size.unwrap_or(512));
    let mut layout = Layout::plan(job.scheme, capacity, sector_size, &partition_specs(file_system, &label, persistence))?;
    if let BiosBoot::Grub2 { .. } = bios_boot {
        layout.mbr_code = MbrCode::BootLoader(grub2::MBR);
    } else if bios_boot.is_supported() {
        // Beide MBR-Varianten von SYSLINUX starten nur den Bootsektor der ersten
        // Partition, das passt auch für den NTFS-Bootcode von Windows.
        layout.mbr_code = MbrCode::BootLoader(match job.scheme {
            PartitionScheme::Mbr => syslinux::MBR,
            PartitionScheme::Gpt => syslinux::GPT_MBR,
        });
    }
    // Alle Zugriffe in ganzen Blöcken, das verlangen Windows und macOS bei rohen Laufwerken.
    let mut device = AlignedDevice::new(SyncingFile::new(&mut file, job.target.is_device()), capacity, DEFAULT_BLOCK);
    layout.write(&mut device)?;
    let placement = layout.partitions[0].1;
    if let BiosBoot::Grub2 { core, .. } = &bios_boot {
        write_grub_core(&mut device, core, placement.offset, sector_size)?;
    }
    let hidden_sectors = u32::try_from(placement.offset / sector_size).unwrap_or(u32::MAX);

    match file_system {
        FileSystem::Fat32 => {
            let slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
            let mut volume = Fat32Writer::new(slice, placement.size, sector_size as u32, &label, hidden_sectors)?;
            copy_tree(&mut iso, &tree, &patches, &bios_boot, &mut volume, cancel, on_progress)?;
            write_extra(&mut volume, &answer_path, extra_answer_file.as_deref())?;
            if let BiosBoot::Syslinux { config } = &bios_boot {
                syslinux::install_on(&mut volume)?;
                if let Some(config) = config {
                    volume.write_file(&["syslinux.cfg".to_string()], config.len() as u64, &mut |out| {
                        Ok(out.write_all(config.as_bytes())?)
                    })?;
                }
            }
            volume.finish()?;
            if let Some((kind, _)) = persistence {
                let placement = layout.partitions[1].1;
                let mut slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
                // ext3 wie bei Rufus, das kennt jedes Live-System.
                format_ext(&mut slice, placement.size, kind.label(), ExtVersion::Ext3, &kind.files())?;
            }
        }
        FileSystem::Ntfs => {
            {
                let mut slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
                let mut volume = NtfsWriter::new(&mut slice, placement.size, sector_size as u32, &label, hidden_sectors)?;
                copy_tree(&mut iso, &tree, &patches, &bios_boot, &mut volume, cancel, on_progress)?;
                write_extra(&mut volume, &answer_path, extra_answer_file.as_deref())?;
                if bios_boot == BiosBoot::Bootmgr {
                    windows::install_boot_code(&mut volume)?;
                }
                volume.finish()?;
            }
            write_uefi_ntfs(&mut device, layout.partitions[1].1)?;
        }
        FileSystem::Exfat => {
            {
                let slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
                let mut volume = ExfatWriter::new(slice, placement.size, sector_size as u32, &label, placement.offset / sector_size)?;
                copy_tree(&mut iso, &tree, &patches, &bios_boot, &mut volume, cancel, on_progress)?;
                write_extra(&mut volume, &answer_path, extra_answer_file.as_deref())?;
                volume.finish()?;
            }
            write_uefi_ntfs(&mut device, layout.partitions[1].1)?;
        }
        FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => unreachable!("run_iso refuses ext"),
    }
    device.flush()?;
    drop(device);

    on_progress(JobProgress { phase: Phase::Syncing, done: 0, total: None });
    crate::syncing::sync(&file, job.target.is_device()).during("syncing")?;

    if job.verify {
        if job.target.is_device() {
            urbformat_platform::drop_caches(&file).during("dropping caches")?;
        }
        let mut device = AlignedDevice::new(&mut file, capacity, DEFAULT_BLOCK);
        if let BiosBoot::Grub2 { core, .. } = &bios_boot {
            let mut stored = vec![0u8; core.len()];
            device.seek(SeekFrom::Start(sector_size))?;
            device.read_exact(&mut stored)?;
            if stored != *core {
                return Err(JobError::Refused("verification of GRUB's core.img failed".into()));
            }
        }
        match file_system {
            FileSystem::Fat32 => {
                let slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
                let mut volume = FatReader::open(slice)?;
                verify_tree(&mut iso, &tree, &patches, &bios_boot, &mut volume, cancel, on_progress)?;
                drop(volume);
                if persistence.is_some() {
                    let placement = layout.partitions[1].1;
                    let mut slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
                    if !is_ext(&mut slice)? {
                        return Err(JobError::Refused("verification of the persistence partition failed".into()));
                    }
                }
            }
            FileSystem::Ntfs => {
                {
                    let slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
                    let mut volume = NtfsReader::open(slice)?;
                    verify_tree(&mut iso, &tree, &patches, &bios_boot, &mut volume, cancel, on_progress)?;
                }
                verify_uefi_ntfs(&mut device, layout.partitions[1].1)?;
            }
            FileSystem::Exfat => {
                {
                    let slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
                    let mut volume = ExfatReader::open(slice)?;
                    verify_tree(&mut iso, &tree, &patches, &bios_boot, &mut volume, cancel, on_progress)?;
                }
                verify_uefi_ntfs(&mut device, layout.partitions[1].1)?;
            }
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => unreachable!("run_iso refuses ext"),
        }
    }

    Ok(IsoReport {
        written: total,
        label,
        file_system: Some(file_system),
        persistence: persistence.map(|(kind, _)| kind),
        uefi_bootable: has_uefi_loader(&tree),
        bios_unsupported: bios_boot.reason(),
        skipped_symlinks: tree.skipped_symlinks.clone(),
        patched_files: patches.keys().filter(|path| !path.eq_ignore_ascii_case(unattend::FILE_NAME)).cloned().collect(),
        answer_file: answer_file.is_some(),
    })
}

/// Writes a file that is not part of the ISO, if there is one.
fn write_extra(volume: &mut dyn TreeWriter, path: &[String], contents: Option<&str>) -> Result<()> {
    if let Some(contents) = contents {
        volume.write_file(path, contents.len() as u64, &mut |out| Ok(out.write_all(contents.as_bytes())?))?;
    }
    Ok(())
}

/// Writes the UEFI:NTFS image into its partition behind the data partition.
fn write_uefi_ntfs<W: Write + Seek>(device: &mut W, placement: Placement) -> Result<()> {
    device.seek(io::SeekFrom::Start(placement.offset))?;
    device.write_all(windows::UEFI_NTFS_IMAGE)?;
    Ok(())
}

fn verify_uefi_ntfs<D: Read + Seek>(device: &mut D, placement: Placement) -> Result<()> {
    let mut stored = vec![0u8; windows::UEFI_NTFS_IMAGE.len()];
    device.seek(io::SeekFrom::Start(placement.offset))?;
    device.read_exact(&mut stored)?;
    if stored != windows::UEFI_NTFS_IMAGE {
        return Err(JobError::Refused("verification of the UEFI:NTFS partition failed".into()));
    }
    Ok(())
}

/// Boot menus often find their files by the volume label (e.g. archisolabel=
/// or CDLABEL=). If the FAT label differs from the ISO label, the
/// configuration files get the new label, as Rufus does it.
fn label_patches<R: Read + io::Seek>(
    iso: &mut IsoReader<R>,
    tree: &Tree,
    iso_label: &str,
    new_label: &str,
) -> Result<HashMap<String, Vec<u8>>> {
    let mut patches = HashMap::new();
    if iso_label.is_empty() || iso_label == new_label {
        return Ok(patches);
    }
    for entry in tree.entries.iter().filter(|e| is_boot_config(e)) {
        let contents = iso.read_file(entry)?;
        if let Some(patched) = replace_label(&contents, iso_label, new_label) {
            patches.insert(entry.path_string(), patched);
        }
    }
    Ok(patches)
}

fn is_boot_config(entry: &Entry) -> bool {
    let name = entry.path.last().map(|n| n.to_ascii_lowercase()).unwrap_or_default();
    !entry.is_dir && entry.size <= MAX_CONFIG_SIZE && (name.ends_with(".cfg") || name.ends_with(".conf"))
}

/// Lines that can name the label: kernel command lines and GRUB searches,
/// the same tokens Rufus handles in `fix_config` (src/iso.c). Menu titles
/// keep the name of the distribution.
const LABEL_TOKENS: [&str; 7] = ["options", "append", "linux", "linuxefi", "$linux", "search", "for"];

/// Replaces the label, also in the escaped form GRUB uses for spaces.
fn replace_label(contents: &[u8], old: &str, new: &str) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(contents);
    let escaped_old = old.replace(' ', "\\x20");
    let escaped_new = new.replace(' ', "\\x20");
    let mut changed = false;
    let lines: Vec<String> = text
        .split_inclusive('\n')
        .map(|line| {
            let token = line.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            if LABEL_TOKENS.contains(&token.as_str()) && (line.contains(old) || line.contains(&escaped_old)) {
                changed = true;
                line.replace(old, new).replace(&escaped_old, &escaped_new)
            } else {
                line.to_string()
            }
        })
        .collect();
    changed.then(|| lines.concat().into_bytes())
}

fn verify_tree<R: Read + io::Seek>(
    iso: &mut IsoReader<R>,
    tree: &Tree,
    patches: &HashMap<String, Vec<u8>>,
    bios_boot: &BiosBoot,
    volume: &mut dyn TreeReader,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(JobProgress),
) -> Result<()> {
    let total = tree.total_file_size();
    let mut done = 0;
    // Von der SYSLINUX-Installation ersetzte Dateien stammen nicht aus dem ISO.
    let checked = |e: &&Entry| !e.is_dir && !bios_boot.replaces(e);
    for entry in tree.entries.iter().filter(checked) {
        volume.read_file(&entry.path, &mut |stored| {
            let mut comparer = Comparer { stored, offset: 0, buffer: Vec::new() };
            match patches.get(&entry.path_string()) {
                Some(contents) => comparer.write_all(contents)?,
                None => iso.copy_file(entry, &mut comparer, cancel, &mut |chunk| {
                    done += chunk;
                    on_progress(JobProgress::new(Phase::Verifying, Progress { done, total: Some(total) }));
                })?,
            }
            comparer.expect_end()
        })
        .map_err(|e| JobError::Refused(format!("verification of {} failed ({e}): the drive returned other data than was written and may be faulty, a bad block check tells", entry.path_string())))?;
    }
    Ok(())
}

/// Compares everything written to it with the stored file.
struct Comparer<'a> {
    stored: &'a mut dyn Read,
    offset: u64,
    buffer: Vec<u8>,
}

impl Comparer<'_> {
    fn expect_end(&mut self) -> urbformat_core::Result<()> {
        let mut extra = [0u8; 1];
        if self.stored.read(&mut extra)? != 0 {
            return Err(urbformat_core::Error::VerifyMismatch { offset: self.offset });
        }
        Ok(())
    }
}

impl Write for Comparer<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buffer.resize(data.len(), 0);
        self.stored.read_exact(&mut self.buffer)?;
        if self.buffer != data {
            let position = self.buffer.iter().zip(data).position(|(a, b)| a != b).unwrap_or(0);
            return Err(io::Error::other(format!("content differs at byte {}", self.offset + position as u64)));
        }
        self.offset += data.len() as u64;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_plain_and_escaped_labels() {
        let config = b"linux /vmlinuz archisolabel=Arch Linux\nsearch --label Arch\\x20Linux\n";
        let patched = replace_label(config, "Arch Linux", "ARCH LINUX").unwrap();
        assert_eq!(
            String::from_utf8(patched).unwrap(),
            "linux /vmlinuz archisolabel=ARCH LINUX\nsearch --label ARCH\\x20LINUX\n"
        );
        assert_eq!(replace_label(b"nothing", "Arch", "ARCH"), None);
        // Menütitel bleiben, nur Kernel- und Suchzeilen ändern sich.
        let menu = b"menuentry \"Start Linux Mint\" {\n  linux /casper/vmlinuz cdrom-label=Linux Mint\n}\n";
        let patched = String::from_utf8(replace_label(menu, "Linux Mint", "LINUX MINT").unwrap()).unwrap();
        assert!(patched.contains("\"Start Linux Mint\"") && patched.contains("cdrom-label=LINUX MINT"));
    }

    #[test]
    fn comparer_finds_differences_and_missing_data() {
        let stored = b"hello world".to_vec();
        let mut reader = stored.as_slice();
        let mut comparer = Comparer { stored: &mut reader, offset: 0, buffer: Vec::new() };
        comparer.write_all(b"hello").unwrap();
        assert!(comparer.expect_end().is_err());
        let mut reader = stored.as_slice();
        let mut comparer = Comparer { stored: &mut reader, offset: 0, buffer: Vec::new() };
        let error = comparer.write_all(b"hellO").unwrap_err();
        assert!(error.to_string().contains("byte 4"));
    }
}
