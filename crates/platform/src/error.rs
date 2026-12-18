// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0} is not supported on this operating system yet")]
    Unsupported(&'static str),

    #[error("administrator rights are required to access {0}")]
    PermissionDenied(String),

    #[error("{0} is in use; close all programs that use it and try again")]
    Busy(String),

    #[error("drive {0} is no longer present")]
    DeviceGone(String),

    #[error("drive {0} has changed since it was selected")]
    DeviceChanged(String),

    #[error("drive {0} must not be written to (system drive or not removable)")]
    NotAllowed(String),

    #[error("could not unmount {path}: {reason}")]
    Unmount { path: String, reason: String },
}

pub type Result<T> = std::result::Result<T, Error>;
