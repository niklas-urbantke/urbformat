// SPDX-License-Identifier: GPL-3.0-or-later
//! Formats a drive with one FAT32 partition: empty and not bootable, the
//! most common use of a USB stick, or with FreeDOS for BIOS updates and
//! firmware tools.

use std::io::Write;

use urbformat_core::aligned::{AlignedDevice, DEFAULT_BLOCK};
use urbformat_core::bootcode::NOT_BOOTABLE_DRIVE;
use urbformat_core::{freedos, syslinux};
use urbformat_core::filesystem::{Fat32Writer, PartitionSlice, fat_label};
use urbformat_core::partition::{Layout, MbrCode, PartitionScheme, PartitionSpec, PartitionType};
use urbformat_core::progress::CancelToken;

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
}

#[derive(Debug, Clone)]
pub struct FormatJob {
    pub target: Target,
    pub scheme: PartitionScheme,
    pub label: String,
    pub include_fixed: bool,
    /// Size of the image file to create when the target is a file.
    pub file_size: Option<u64>,
    pub boot: FormatBoot,
}

/// Returns the label as written (adjusted to the FAT rules).
pub fn run_format(job: &FormatJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<String> {
    on_progress(JobProgress { phase: Phase::Preparing, done: 0, total: None });
    if job.boot != FormatBoot::None && job.scheme != PartitionScheme::Mbr {
        // DOS kennt keine GPT, das BIOS startet es nur von einer MBR-Partition.
        return Err(JobError::Refused("FreeDOS needs the MBR partition scheme".into()));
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
    let label = fat_label(&job.label);
    let sector_size = u64::from(opened.sector_size.unwrap_or(512));
    let spec = PartitionSpec { kind: PartitionType::Fat32, size: None, name: label.clone() };
    let mut layout = Layout::plan(job.scheme, capacity, sector_size, &[spec])?;
    layout.mbr_code = match job.boot {
        FormatBoot::None => MbrCode::Message(NOT_BOOTABLE_DRIVE),
        FormatBoot::FreeDos { .. } => MbrCode::BootLoader(syslinux::MBR),
    };
    let placement = layout.partitions[0].1;
    {
        let mut device = AlignedDevice::new(SyncingFile::new(&mut file, job.target.is_device()), capacity, DEFAULT_BLOCK);
        layout.write(&mut device)?;
        let slice = PartitionSlice::new(&mut device, placement.offset, placement.size)?;
        let hidden_sectors = u32::try_from(placement.offset / sector_size).unwrap_or(u32::MAX);
        let mut volume = Fat32Writer::new(slice, placement.size, sector_size as u32, &label, hidden_sectors)?;
        if let FormatBoot::FreeDos { keyboard } = &job.boot {
            freedos::install_on(&mut volume, keyboard.as_deref())?;
        }
        volume.finish()?;
        device.flush()?;
    }
    on_progress(JobProgress { phase: Phase::Syncing, done: 0, total: None });
    crate::syncing::sync(&file, job.target.is_device())?;
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use urbformat_core::filesystem::FatReader;

    #[test]
    fn creates_an_empty_fat32_volume() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let job = FormatJob {
            target: Target::File(out.path().into()),
            scheme: PartitionScheme::Mbr,
            label: "Meine Daten".into(),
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
}
