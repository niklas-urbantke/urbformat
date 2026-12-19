// SPDX-License-Identifier: GPL-3.0-or-later
//! DD mode: writes an image 1:1 to a drive or into a file.

use std::fs::{File, OpenOptions};
use std::path::PathBuf;

use urbformat_core::image;
use urbformat_core::progress::CancelToken;
use urbformat_core::source::ImageSource;
use urbformat_core::write::{self, WriteOptions};
use urbformat_platform::Device;

use crate::{JobError, JobProgress, Phase, Result};

#[derive(Debug, Clone)]
pub enum Target {
    Device(Device),
    File(PathBuf),
}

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

    let (mut file, options) = match &job.target {
        Target::Device(device) => open_device(device, job.include_fixed)?,
        Target::File(path) => {
            let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path)?;
            (file, WriteOptions::default())
        }
    };
    cancel.check()?;

    let mut source = ImageSource::open(&job.image)?;
    let written = write::write_image(&mut source, &mut file, &options, cancel, &mut |p| {
        on_progress(JobProgress::new(Phase::Writing, p));
    })?;

    on_progress(JobProgress { phase: Phase::Syncing, done: 0, total: None });
    file.sync_all()?;

    if job.verify {
        if matches!(job.target, Target::Device(_)) {
            // Sonst käme die Prüfung aus dem Zwischenspeicher statt von der Hardware.
            urbformat_platform::drop_caches(&file)?;
        }
        write::verify_image(&job.image, &mut file, written, cancel, &mut |p| {
            on_progress(JobProgress::new(Phase::Verifying, p));
        })?;
    }
    Ok(written)
}

fn open_device(device: &Device, include_fixed: bool) -> Result<(File, WriteOptions)> {
    if !device.is_candidate(include_fixed) {
        let reason = if device.is_system {
            "it holds the running system"
        } else {
            "it is a fixed drive or external hard disk"
        };
        return Err(JobError::Refused(format!("refusing to write to {}: {reason}", device.display_name())));
    }
    if !device.mountpoints.is_empty() {
        urbformat_platform::unmount(device)?;
    }
    let file = urbformat_platform::open_for_write(device, include_fixed)?;
    let options = WriteOptions { capacity: Some(device.size), sector_size: Some(device.sector_size), wipe_tail: true };
    Ok((file, options))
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
