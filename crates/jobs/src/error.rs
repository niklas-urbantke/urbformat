// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error(transparent)]
    Core(#[from] urbformat_core::Error),

    #[error(transparent)]
    Platform(#[from] urbformat_platform::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Refused(String),
}

impl JobError {
    pub fn is_cancelled(&self) -> bool {
        matches!(self, JobError::Core(urbformat_core::Error::Cancelled))
    }
}

pub type Result<T> = std::result::Result<T, JobError>;
