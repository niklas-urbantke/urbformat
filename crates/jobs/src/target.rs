// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening the write target, shared by all jobs.

use std::fs::OpenOptions;
use std::path::PathBuf;

use urbformat_platform::{Device, DriveFile};

use crate::{JobError, Result};

#[derive(Debug, Clone)]
pub enum Target {
    Device(Device),
    File(PathBuf),
}

impl Target {
    pub fn is_device(&self) -> bool {
        matches!(self, Target::Device(_))
    }
}

/// Opened target with what is known about its geometry.
pub(crate) struct OpenTarget {
    pub file: DriveFile,
    pub capacity: Option<u64>,
    pub sector_size: Option<u32>,
}

/// Checks the safety rules once more, unmounts and opens exclusively.
pub(crate) fn open(target: &Target, include_fixed: bool, truncate_file: bool) -> Result<OpenTarget> {
    match target {
        Target::Device(device) => {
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
            Ok(OpenTarget { file, capacity: Some(device.size), sector_size: Some(device.sector_size) })
        }
        Target::File(path) => {
            let file = OpenOptions::new().read(true).write(true).create(true).truncate(truncate_file).open(path)?;
            let length = file.metadata()?.len();
            Ok(OpenTarget { file: file.into(), capacity: (length > 0).then_some(length), sector_size: None })
        }
    }
}
