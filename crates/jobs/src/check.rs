// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks a drive for bad blocks and fake capacity. Destroys all data on it.

use std::fs::File;
use std::time::{SystemTime, UNIX_EPOCH};

use urbformat_core::progress::CancelToken;
use urbformat_core::surface::{self, BadRanges, SECTOR, SurfaceReport};

use crate::syncing::SyncingFile;
use crate::target::{self, Target};
use crate::{JobError, JobProgress, Phase, Result};

pub const MAX_PASSES: u32 = 4;

#[derive(Debug, Clone)]
pub struct CheckJob {
    pub target: Target,
    /// 1 to 4. Every pass writes and reads the whole range once.
    pub passes: u32,
    /// Test only the first bytes, e.g. for a quick look. The capacity
    /// probe always covers the whole drive.
    pub length: Option<u64>,
    pub include_fixed: bool,
}

/// Sync and drop the cache, so that reading reaches the hardware.
fn settle(file: &File, is_device: bool) -> Result<()> {
    crate::syncing::sync(file, is_device)?;
    if is_device {
        urbformat_platform::drop_caches(file)?;
    }
    Ok(())
}

pub fn run_check(job: &CheckJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<SurfaceReport> {
    if !(1..=MAX_PASSES).contains(&job.passes) {
        return Err(JobError::Refused(format!("the number of passes must be between 1 and {MAX_PASSES}")));
    }
    on_progress(JobProgress { phase: Phase::Preparing, done: 0, total: None });
    let opened = target::open(&job.target, job.include_fixed, false)?;
    let mut file = opened.file;
    let is_device = job.target.is_device();
    let capacity = opened.capacity.ok_or_else(|| JobError::Refused("the target is empty".into()))?;
    // Rohe Laufwerke unter Windows und macOS verlangen ganze Sektoren.
    let sector = u64::from(opened.sector_size.unwrap_or(512)).max(SECTOR);
    let length = job.length.unwrap_or(capacity).min(capacity) / sector * sector;

    on_progress(JobProgress { phase: Phase::Probing, done: 0, total: None });
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let estimate = surface::probe_capacity(&mut *file, capacity, seed, &mut |file| {
        settle(file, is_device).map_err(|error| match error {
            JobError::Io(error) => urbformat_core::Error::Io(error),
            other => urbformat_core::Error::Io(std::io::Error::other(other.to_string())),
        })
    })?;

    let mut all = BadRanges::default();
    for pass in 0..job.passes {
        let seed = surface::pass_seed(pass) ^ seed;
        let mut bad = BadRanges::default();
        {
            let mut output = SyncingFile::new(&mut file, is_device);
            surface::write_pass(&mut output, length, seed, &mut bad, cancel, &mut |p| {
                on_progress(JobProgress::new(Phase::CheckWriting, p));
            })?;
        }
        settle(&file, is_device)?;
        surface::read_pass(&mut *file, length, seed, &mut bad, cancel, &mut |p| {
            on_progress(JobProgress::new(Phase::CheckReading, p));
        })?;
        all.merge(&bad);
    }

    let mut report = all.report(length, job.passes);
    if let Some(estimate) = estimate {
        report.usable_size = Some(report.usable_size.map_or(estimate, |size| size.min(estimate)));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn healthy_image_file_passes() {
        let out = tempfile::NamedTempFile::new().unwrap();
        out.as_file().set_len(16 * 1024 * 1024).unwrap();
        let job = CheckJob { target: Target::File(out.path().into()), passes: 2, length: None, include_fixed: false };
        let mut phases = Vec::new();
        let report = run_check(&job, &CancelToken::new(), &mut |p| {
            if phases.last() != Some(&p.phase) {
                phases.push(p.phase);
            }
        })
        .unwrap();
        assert_eq!(report, SurfaceReport { tested: 16 * 1024 * 1024, passes: 2, ..Default::default() });
        assert_eq!(
            phases,
            [Phase::Preparing, Phase::Probing, Phase::CheckWriting, Phase::CheckReading, Phase::CheckWriting, Phase::CheckReading]
        );
    }

    #[test]
    fn refuses_invalid_pass_count() {
        let out = tempfile::NamedTempFile::new().unwrap();
        let job = CheckJob { target: Target::File(out.path().into()), passes: 0, length: None, include_fixed: false };
        assert!(run_check(&job, &CancelToken::new(), &mut |_| {}).is_err());
    }
}
