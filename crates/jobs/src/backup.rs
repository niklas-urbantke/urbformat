// SPDX-License-Identifier: GPL-3.0-or-later
//! Saves a drive as a raw image file (DD image), as a fixed VHD or as a
//! dynamic VHDX, which leaves out empty blocks.

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;

use urbformat_core::progress::{CancelToken, Progress};
use urbformat_core::virtual_disk::{VhdxWriter, vhd};
use urbformat_platform::Device;

use crate::{JobError, JobProgress, Phase, Result};

const CHUNK: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct BackupJob {
    pub device: Device,
    pub output: PathBuf,
    /// Reads only the first bytes, for example to test the boot area.
    pub length: Option<u64>,
    pub format: BackupFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackupFormat {
    /// The bytes of the drive, nothing else.
    #[default]
    Raw,
    /// Fixed VHD: the raw bytes followed by a footer, Windows mounts it directly.
    Vhd,
    /// Dynamic VHDX: blocks of zeros are left out, Windows mounts it directly.
    Vhdx,
}

impl BackupFormat {
    /// VHD or VHDX by the file extension, raw otherwise.
    pub fn from_path(path: &std::path::Path) -> Self {
        match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("vhd") => BackupFormat::Vhd,
            Some("vhdx") => BackupFormat::Vhdx,
            _ => BackupFormat::Raw,
        }
    }
}

/// Returns the number of bytes saved.
pub fn run_backup(job: &BackupJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<u64> {
    on_progress(JobProgress { phase: Phase::Preparing, done: 0, total: None });
    let mut input = urbformat_platform::open_for_read(&job.device)?;
    let total = job.length.map_or(job.device.size, |length| length.min(job.device.size));
    if job.format == BackupFormat::Vhd && (total > vhd::MAX_SIZE || total % 512 != 0) {
        return Err(JobError::Refused("VHD holds at most 2040 GB in whole sectors".into()));
    }
    if job.format == BackupFormat::Vhdx {
        let ids = [0; 3].map(|_: u8| *uuid::Uuid::new_v4().as_bytes());
        // Erst prüfen, dann die Datei anlegen: eine abgelehnte Größe soll keine leere Datei hinterlassen.
        VhdxWriter::<File>::check_size(total)?;
        let mut writer = VhdxWriter::new(File::create(&job.output)?, total, ids)?;
        copy_exact(&mut input, &mut writer, total, cancel, on_progress)?;
        writer.finish()?.sync_all()?;
        return Ok(total);
    }
    let mut output = BufWriter::with_capacity(CHUNK, File::create(&job.output)?);
    copy_exact(&mut input, &mut output, total, cancel, on_progress)?;
    if job.format == BackupFormat::Vhd {
        output.write_all(&vhd_footer(total))?;
    }
    output.flush()?;
    output.get_ref().sync_all()?;
    Ok(total)
}

fn vhd_footer(size: u64) -> [u8; vhd::FOOTER_SIZE] {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    vhd::fixed_footer(size, now, *uuid::Uuid::new_v4().as_bytes())
}

fn copy_exact(
    input: &mut dyn Read,
    output: &mut dyn Write,
    total: u64,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(JobProgress),
) -> Result<()> {
    let mut buffer = vec![0u8; CHUNK];
    let mut done = 0;
    while done < total {
        cancel.check()?;
        let length = (total - done).min(CHUNK as u64) as usize;
        input.read_exact(&mut buffer[..length])?;
        output.write_all(&buffer[..length])?;
        done += length as u64;
        on_progress(JobProgress::new(Phase::Reading, Progress { done, total: Some(total) }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_exactly_the_requested_length() {
        let data: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
        let mut output = Vec::new();
        let mut last = None;
        copy_exact(&mut data.as_slice(), &mut output, 6000, &CancelToken::new(), &mut |p| last = Some(p)).unwrap();
        assert_eq!(output, &data[..6000]);
        assert_eq!(last.map(|p| (p.done, p.total)), Some((6000, Some(6000))));
    }

    #[test]
    fn qemu_img_reads_the_vhd() {
        assert_eq!(BackupFormat::from_path(std::path::Path::new("stick.VHD")), BackupFormat::Vhd);
        assert_eq!(BackupFormat::from_path(std::path::Path::new("stick.img")), BackupFormat::Raw);
        assert_eq!(BackupFormat::from_path(std::path::Path::new("stick.vhdx")), BackupFormat::Vhdx);
        let file = tempfile::Builder::new().suffix(".vhd").tempfile().unwrap();
        let size = 64u64 << 20;
        let mut contents = vec![0u8; size as usize];
        contents[510] = 0x55;
        contents.extend_from_slice(&vhd_footer(size));
        std::fs::write(file.path(), contents).unwrap();
        let Ok(output) = std::process::Command::new("qemu-img").args(["info", "--output=json", "-f", "vpc"]).arg(file.path()).output() else {
            eprintln!("qemu-img missing, check skipped");
            return;
        };
        let info = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{info}");
        assert!(info.contains("\"virtual-size\": 67108864"), "{info}");
    }
}
