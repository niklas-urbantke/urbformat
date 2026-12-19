// SPDX-License-Identifier: GPL-3.0-or-later
//! Saves a drive as a raw image file (DD image).

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;

use urbformat_core::progress::{CancelToken, Progress};
use urbformat_platform::Device;

use crate::{JobProgress, Phase, Result};

const CHUNK: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct BackupJob {
    pub device: Device,
    pub output: PathBuf,
    /// Reads only the first bytes, for example to test the boot area.
    pub length: Option<u64>,
}

/// Returns the number of bytes saved.
pub fn run_backup(job: &BackupJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<u64> {
    on_progress(JobProgress { phase: Phase::Preparing, done: 0, total: None });
    let mut input = urbformat_platform::open_for_read(&job.device)?;
    let total = job.length.map_or(job.device.size, |length| length.min(job.device.size));
    let mut output = BufWriter::with_capacity(CHUNK, File::create(&job.output)?);
    copy_exact(&mut input, &mut output, total, cancel, on_progress)?;
    output.flush()?;
    output.get_ref().sync_all()?;
    Ok(total)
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
}
