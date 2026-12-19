// SPDX-License-Identifier: GPL-3.0-or-later
//! Formats a drive with one partition: empty and not bootable, the most
//! common use of a USB stick (FAT32, NTFS, exFAT or ext), or FAT32 with
//! FreeDOS for BIOS updates and firmware tools, with the UEFI shell, or
//! FAT32 or NTFS with Grub4DOS.

use std::io::Write;

use urbformat_core::aligned::{AlignedDevice, DEFAULT_BLOCK};
use urbformat_core::bootcode::NOT_BOOTABLE_DRIVE;
use urbformat_core::filesystem::TreeWriter;
use urbformat_core::{freedos, grub4dos, syslinux, uefi_shell};
use urbformat_core::filesystem::{ExfatWriter, Fat32Writer, NtfsWriter, PartitionSlice};
use urbformat_core::partition::{Layout, MbrCode, PartitionScheme, PartitionSpec, PartitionType};
use urbformat_core::progress::CancelToken;

use crate::file_system::FileSystem;
use crate::syncing::SyncingFile;
use crate::target::{self, Target};
use crate::{JobError, JobProgress, Phase, Result};

/// What goes onto the freshly formatted drive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FormatBoot {
    #[default]
    None,
    /// FreeDOS, with a keyboard layout such as "de" (`None`: US layout).
    FreeDos { keyboard: Option<String> },
    /// The UEFI shell as default boot file, for x64, AArch64 and IA32.
    UefiShell,
    /// Grub4DOS for BIOS PCs, on FAT32 or NTFS.
    Grub4Dos,
}

#[derive(Debug, Clone)]
pub struct FormatJob {
    pub target: Target,
    pub scheme: PartitionScheme,
    pub label: String,
    pub file_system: FileSystem,
    pub include_fixed: bool,
    /// Size of the image file to create when the target is a file.
    pub file_size: Option<u64>,
    pub boot: FormatBoot,
}

/// Returns the label as written (adjusted to the rules of the file system).
pub fn run_format(job: &FormatJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<String> {
    on_progress(JobProgress { phase: Phase::Preparing, done: 0, total: None });
    // DOS kennt keine GPT, das BIOS startet es nur von einer MBR-Partition. Der Lader von
    // Grub4DOS liegt hinter dem MBR, wo bei GPT die Partitionstabelle steht.
    match job.boot {
        FormatBoot::FreeDos { .. } if job.scheme != PartitionScheme::Mbr => {
            return Err(JobError::Refused("FreeDOS needs the MBR partition scheme".into()));
        }
        FormatBoot::Grub4Dos if job.scheme != PartitionScheme::Mbr => {
            return Err(JobError::Refused("Grub4DOS needs the MBR partition scheme".into()));
        }
        _ => {}
    }
    // UEFI liest sicher nur FAT, darum auch die Shell nur auf FAT32.
    match job.boot {
        FormatBoot::FreeDos { .. } if job.file_system != FileSystem::Fat32 => {
            return Err(JobError::Refused("FreeDOS needs FAT32".into()));
        }
        FormatBoot::UefiShell if job.file_system != FileSystem::Fat32 => {
            return Err(JobError::Refused("the UEFI shell needs FAT32".into()));
        }
        FormatBoot::Grub4Dos if !matches!(job.file_system, FileSystem::Fat32 | FileSystem::Ntfs) => {
            return Err(JobError::Refused("Grub4DOS needs FAT32 or NTFS".into()));
        }
        _ => {}
    }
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
    cancel.check()?;

    on_progress(JobProgress { phase: Phase::Formatting, done: 0, total: None });
    let label = job.file_system.label(&job.label);
    let sector_size = u64::from(opened.sector_size.unwrap_or(512));
    // Mit GPT bekommt die Shell eine EFI-Systempartition, die Firmware sucht dort zuerst.
    let kind = match (&job.boot, job.scheme) {
        (FormatBoot::UefiShell, PartitionScheme::Gpt) => PartitionType::EfiSystem,
        _ => job.file_system.partition_type(),
    };
    let spec = PartitionSpec { kind, size: None, name: label.clone() };
    let mut layout = Layout::plan(job.scheme, capacity, sector_size, &[spec])?;
    layout.mbr_code = match job.boot {
        FormatBoot::None | FormatBoot::UefiShell => MbrCode::Message(NOT_BOOTABLE_DRIVE),
        FormatBoot::Grub4Dos => MbrCode::BootLoader(grub4dos::MBR),
        FormatBoot::FreeDos { .. } => MbrCode::BootLoader(syslinux::MBR),
    };
    let placement = layout.partitions[0].1;
    {
        let mut device = AlignedDevice::new(SyncingFile::new(&mut file, job.target.is_device()), capacity, DEFAULT_BLOCK);
        layout.write(&mut device)?;
        if job.boot == FormatBoot::Grub4Dos {
            crate::bios::write_mbr_loader(&mut device, grub4dos::BOOT_SECTORS, placement.offset, sector_size)?;
        }
        let mut slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
        let hidden_sectors = u32::try_from(placement.offset / sector_size).unwrap_or(u32::MAX);
        match job.file_system {
            FileSystem::Fat32 => {
                let mut volume = Fat32Writer::new(slice, placement.size, sector_size as u32, &label, hidden_sectors)?;
                match &job.boot {
                    FormatBoot::FreeDos { keyboard } => freedos::install_on(&mut volume, keyboard.as_deref())?,
                    FormatBoot::UefiShell => uefi_shell::install_on(&mut volume)?,
                    FormatBoot::Grub4Dos => write_grldr(&mut volume)?,
                    FormatBoot::None => {}
                }
                volume.finish()?;
            }
            FileSystem::Ntfs => {
                let mut volume = NtfsWriter::new(&mut slice, placement.size, sector_size as u32, &label, hidden_sectors)?;
                if job.boot == FormatBoot::Grub4Dos {
                    write_grldr(&mut volume)?;
                }
                volume.finish()?;
            }
            FileSystem::Exfat => {
                ExfatWriter::new(slice, placement.size, sector_size as u32, &label, placement.offset / sector_size)?.finish()?;
            }
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => {
                let version = job.file_system.ext_version().expect("ext file system");
                urbformat_core::filesystem::format_ext(&mut slice, placement.size, &label, version, &[])?;
            }
        }
        device.flush()?;
    }
    on_progress(JobProgress { phase: Phase::Syncing, done: 0, total: None });
    crate::syncing::sync(&file, job.target.is_device())?;
    Ok(label)
}

/// grldr in the root directory, where the loader behind the MBR looks for it.
fn write_grldr(volume: &mut dyn TreeWriter) -> urbformat_core::Result<()> {
    let (name, data) = grub4dos::GRLDR;
    volume.write_file(&[name.to_string()], data.len() as u64, &mut |out| Ok(out.write_all(data)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use urbformat_core::filesystem::{FatReader, NtfsReader};

    #[test]
    fn creates_an_empty_fat32_volume() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let job = FormatJob {
            target: Target::File(out.path().into()),
            scheme: PartitionScheme::Mbr,
            label: "Meine Daten".into(),
            file_system: FileSystem::Fat32,
            include_fixed: false,
            file_size: Some(64 * 1024 * 1024),
            boot: FormatBoot::None,
        };
        let label = run_format(&job, &CancelToken::new(), &mut |_| {}).unwrap();
        assert_eq!(label, "MEINE DATEN");
        let mut disk = std::fs::OpenOptions::new().read(true).write(true).open(out.path()).unwrap();
        let slice = PartitionSlice::new(&mut disk, 1024 * 1024, 63 * 1024 * 1024).unwrap();
        let reader = FatReader::open(slice).unwrap();
        assert!(reader.is_fat32());
        assert_eq!(reader.volume_label(), "MEINE DATEN");
        assert!(reader.list("").unwrap().is_empty());
    }

    #[test]
    fn installs_freedos() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let mut job = FormatJob {
            target: Target::File(out.path().into()),
            scheme: PartitionScheme::Gpt,
            label: "FREEDOS".into(),
            file_system: FileSystem::Fat32,
            include_fixed: false,
            file_size: Some(64 * 1024 * 1024),
            boot: FormatBoot::FreeDos { keyboard: Some("de".into()) },
        };
        assert!(run_format(&job, &CancelToken::new(), &mut |_| {}).is_err());
        job.scheme = PartitionScheme::Mbr;
        run_format(&job, &CancelToken::new(), &mut |_| {}).unwrap();
        let mut disk = std::fs::OpenOptions::new().read(true).write(true).open(out.path()).unwrap();
        let slice = PartitionSlice::new(&mut disk, 1024 * 1024, 63 * 1024 * 1024).unwrap();
        let mut reader = FatReader::open(slice).unwrap();
        let mut autoexec = Vec::new();
        reader.read_file(&["AUTOEXEC.BAT".to_string()], &mut |data| Ok(std::io::copy(data, &mut autoexec).map(|_| ())?)).unwrap();
        assert!(String::from_utf8(autoexec).unwrap().contains("KEYB DE"));
        assert!(reader.list("LOCALE").unwrap().iter().any(|name| name == "KEYB.EXE"));
    }

    #[test]
    fn installs_the_uefi_shell() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let mut job = FormatJob {
            target: Target::File(out.path().into()),
            scheme: PartitionScheme::Gpt,
            label: "UEFI_SHELL".into(),
            file_system: FileSystem::Ntfs,
            include_fixed: false,
            file_size: Some(64 * 1024 * 1024),
            boot: FormatBoot::UefiShell,
        };
        assert!(run_format(&job, &CancelToken::new(), &mut |_| {}).is_err());
        job.file_system = FileSystem::Fat32;
        run_format(&job, &CancelToken::new(), &mut |_| {}).unwrap();
        let mut disk = std::fs::OpenOptions::new().read(true).write(true).open(out.path()).unwrap();
        let slice = PartitionSlice::new(&mut disk, 1024 * 1024, 62 * 1024 * 1024).unwrap();
        let mut reader = FatReader::open(slice).unwrap();
        let mut shell = Vec::new();
        reader.read_file(&["EFI".to_string(), "BOOT".to_string(), "BOOTX64.EFI".to_string()], &mut |data| {
            Ok(std::io::copy(data, &mut shell).map(|_| ())?)
        }).unwrap();
        assert_eq!(shell.as_slice(), urbformat_core::uefi_shell::BOOT_FILES[0].1);
        assert_eq!(reader.list("EFI/BOOT").unwrap().len(), 3);
    }

    #[test]
    fn creates_an_empty_ntfs_volume() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let mut job = FormatJob {
            target: Target::File(out.path().into()),
            scheme: PartitionScheme::Gpt,
            label: "Große Daten".into(),
            file_system: FileSystem::Ntfs,
            include_fixed: false,
            file_size: Some(64 * 1024 * 1024),
            boot: FormatBoot::FreeDos { keyboard: None },
        };
        assert!(run_format(&job, &CancelToken::new(), &mut |_| {}).is_err(), "FreeDOS needs FAT32");
        job.boot = FormatBoot::None;
        assert_eq!(run_format(&job, &CancelToken::new(), &mut |_| {}).unwrap(), "Große Daten");
        let mut disk = std::fs::OpenOptions::new().read(true).write(true).open(out.path()).unwrap();
        // GPT: erste Partition ab 1 MiB, am Ende bleibt Platz für die Sicherung der Tabelle.
        let slice = PartitionSlice::new(&mut disk, 1024 * 1024, 62 * 1024 * 1024).unwrap();
        let mut reader = NtfsReader::open(slice).unwrap();
        assert_eq!(reader.volume_label().unwrap(), "Große Daten");
        // Im Wurzelverzeichnis stehen nur die Systemdateien ($MFT, $Bitmap, ...) und "." selbst.
        let names = reader.list(&[]).unwrap();
        assert!(names.iter().any(|name| name == "$MFT"));
        assert!(names.iter().all(|name| name.starts_with('$') || name == "."), "{names:?}");
    }

    #[test]
    fn installs_grub4dos_on_ntfs() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let mut job = FormatJob {
            target: Target::File(out.path().into()),
            scheme: PartitionScheme::Gpt,
            label: "GRUB4DOS".into(),
            file_system: FileSystem::Ntfs,
            include_fixed: false,
            file_size: Some(64 * 1024 * 1024),
            boot: FormatBoot::Grub4Dos,
        };
        assert!(run_format(&job, &CancelToken::new(), &mut |_| {}).is_err());
        job.scheme = PartitionScheme::Mbr;
        run_format(&job, &CancelToken::new(), &mut |_| {}).unwrap();
        let image = std::fs::read(out.path()).unwrap();
        assert_eq!(&image[..440], grub4dos::MBR);
        assert_eq!(&image[512..512 + grub4dos::BOOT_SECTORS.len()], grub4dos::BOOT_SECTORS);
        let mut disk = std::fs::OpenOptions::new().read(true).write(true).open(out.path()).unwrap();
        let slice = PartitionSlice::new(&mut disk, 1024 * 1024, 63 * 1024 * 1024).unwrap();
        let mut reader = NtfsReader::open(slice).unwrap();
        assert!(reader.list(&[]).unwrap().iter().any(|name| name == "grldr"));
    }

    #[test]
    fn creates_an_ext4_volume() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let job = FormatJob {
            target: Target::File(out.path().into()),
            scheme: PartitionScheme::Mbr,
            label: "Linux Daten".into(),
            file_system: FileSystem::Ext4,
            include_fixed: false,
            file_size: Some(64 * 1024 * 1024),
            boot: FormatBoot::None,
        };
        assert_eq!(run_format(&job, &CancelToken::new(), &mut |_| {}).unwrap(), "Linux Daten");
        let mut disk = std::fs::File::open(out.path()).unwrap();
        // MBR-Typ 0x83 für Linux
        let mut mbr = [0u8; 512];
        std::io::Read::read_exact(&mut disk, &mut mbr).unwrap();
        assert_eq!(mbr[446 + 4], 0x83);
        let mut slice = PartitionSlice::new(&mut disk, 1024 * 1024, 63 * 1024 * 1024).unwrap();
        assert!(urbformat_core::filesystem::is_ext(&mut slice).unwrap());
    }
}
