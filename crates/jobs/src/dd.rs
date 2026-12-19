// SPDX-License-Identifier: GPL-3.0-or-later
//! DD mode: writes an image 1:1 to a drive or into a file.

use std::path::PathBuf;

use urbformat_core::aligned::{AlignedDevice, DEFAULT_BLOCK};
use urbformat_core::image;
use urbformat_core::progress::CancelToken;
use urbformat_core::source::ImageSource;
use urbformat_core::write::{self, WriteOptions};

use crate::syncing::SyncingFile;
use crate::target::{self, Target};
use crate::error::During;
use crate::{JobError, JobProgress, Phase, Result};

#[derive(Debug, Clone)]
pub struct DdJob {
    pub image: PathBuf,
    pub target: Target,
    pub verify: bool,
    /// Allows fixed drives and external hard disks as target.
    pub include_fixed: bool,
    /// Writes images that do not look suitable for DD mode anyway.
    pub force: bool,
}

/// Runs the job and returns the number of image bytes written.
pub fn run_dd(job: &DdJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<u64> {
    let info = image::inspect(&job.image)?;
    if !info.suits_dd_mode() && !job.force {
        return Err(JobError::Refused(
            "the image does not look suitable for DD mode and would most likely not boot".into(),
        ));
    }
    on_progress(JobProgress { phase: Phase::Preparing, done: 0, total: None });

    let target = target::open(&job.target, job.include_fixed, true)?;
    let mut file = target.file;
    let options = if job.target.is_device() {
        WriteOptions { capacity: target.capacity, sector_size: target.sector_size, wipe_tail: true }
    } else {
        WriteOptions::default()
    };
    cancel.check()?;

    let mut source = ImageSource::open(&job.image)?;
    let mut output = SyncingFile::new(&mut file, job.target.is_device());
    let written = write::write_image(&mut source, &mut output, &options, cancel, &mut |p| {
        on_progress(JobProgress::new(Phase::Writing, p));
    })
    .during("writing")?;

    on_progress(JobProgress { phase: Phase::Syncing, done: 0, total: None });
    crate::syncing::sync(&file, job.target.is_device()).during("syncing")?;

    if job.verify {
        if job.target.is_device() {
            // Sonst käme die Prüfung aus dem Zwischenspeicher statt von der Hardware.
            urbformat_platform::drop_caches(&file).during("dropping caches")?;
        }
        on_progress(JobProgress { phase: Phase::Verifying, done: 0, total: Some(written) });
        // Das Image endet selten auf einer Sektorgrenze, das Zurücklesen muss es aber.
        let size = match target.capacity {
            Some(size) => size,
            None => file.metadata().during("reading the target size")?.len(),
        };
        let mut device = AlignedDevice::new(&mut file, size, DEFAULT_BLOCK);
        write::verify_image(&job.image, &mut device, written, cancel, &mut |p| {
            on_progress(JobProgress::new(Phase::Verifying, p));
        })
        .during("verifying")?;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn disk_image() -> tempfile::NamedTempFile {
        let mut data = vec![0x5au8; 64 * 1024];
        data[446 + 4] = 0x0c;
        data[510] = 0x55;
        data[511] = 0xaa;
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&data).unwrap();
        file
    }

    #[test]
    fn writes_and_verifies_into_file_with_phases_in_order() {
        let image = disk_image();
        let out = tempfile::NamedTempFile::new().unwrap();
        let job = DdJob {
            image: image.path().into(),
            target: Target::File(out.path().into()),
            verify: true,
            include_fixed: false,
            force: false,
        };
        let mut phases = Vec::new();
        let written = run_dd(&job, &CancelToken::new(), &mut |p| {
            if phases.last() != Some(&p.phase) {
                phases.push(p.phase);
            }
        })
        .unwrap();
        assert_eq!(written, 64 * 1024);
        assert_eq!(phases, vec![Phase::Preparing, Phase::Writing, Phase::Syncing, Phase::Verifying]);
        assert_eq!(std::fs::read(out.path()).unwrap(), std::fs::read(image.path()).unwrap());
    }

    #[test]
    fn refuses_unsuitable_image_unless_forced() {
        let mut image = tempfile::NamedTempFile::new().unwrap();
        image.write_all(&[0u8; 4096]).unwrap();
        let out = tempfile::NamedTempFile::new().unwrap();
        let mut job = DdJob {
            image: image.path().into(),
            target: Target::File(out.path().into()),
            verify: false,
            include_fixed: false,
            force: false,
        };
        assert!(matches!(run_dd(&job, &CancelToken::new(), &mut |_| {}), Err(JobError::Refused(_))));
        job.force = true;
        assert!(run_dd(&job, &CancelToken::new(), &mut |_| {}).is_ok());
    }

    #[test]
    fn cancelled_job_reports_cancellation() {
        let image = disk_image();
        let out = tempfile::NamedTempFile::new().unwrap();
        let job = DdJob {
            image: image.path().into(),
            target: Target::File(out.path().into()),
            verify: false,
            include_fixed: false,
            force: false,
        };
        let cancel = CancelToken::new();
        cancel.cancel();
        let error = run_dd(&job, &cancel, &mut |_| {}).unwrap_err();
        assert!(error.is_cancelled());
    }
}
