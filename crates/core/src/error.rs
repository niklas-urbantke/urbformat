// SPDX-License-Identifier: GPL-3.0-or-later

/// Errors of the core operations.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("operation cancelled")]
    Cancelled,

    #[error("verification failed at byte offset {offset}: the drive returned other data than was written and may be faulty, a bad block check tells")]
    VerifyMismatch { offset: u64 },

    #[error("target is too small: the image needs {needed} bytes, the target has {available} bytes")]
    TargetTooSmall { needed: u64, available: u64 },

    #[error("unknown hash algorithm: {0}")]
    UnknownHashAlgorithm(String),

    #[error("the image cannot be read: {0}")]
    InvalidImage(String),

    #[error("{0}")]
    Unsupported(String),

    #[error("file system error: {0}")]
    FileSystem(String),
}

pub type Result<T> = std::result::Result<T, Error>;
