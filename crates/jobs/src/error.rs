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

    /// Names the step that failed, because "I/O error" alone does not say
    /// whether writing, syncing or reading back went wrong.
    #[error("{step}: {source}")]
    Step { step: &'static str, source: Box<JobError> },
}

/// Adds the failed step to an error, e.g. `.during("syncing")`.
pub(crate) trait During<T> {
    fn during(self, step: &'static str) -> Result<T>;
}

impl<T, E: Into<JobError>> During<T> for std::result::Result<T, E> {
    fn during(self, step: &'static str) -> Result<T> {
        self.map_err(|error| JobError::Step { step, source: Box::new(error.into()) })
    }
}

impl JobError {
    pub fn is_cancelled(&self) -> bool {
        match self {
            JobError::Core(urbformat_core::Error::Cancelled) => true,
            JobError::Step { source, .. } => source.is_cancelled(),
            _ => false,
        }
    }
}

pub type Result<T> = std::result::Result<T, JobError>;
