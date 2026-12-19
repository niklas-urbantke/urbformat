// SPDX-License-Identifier: GPL-3.0-or-later
//! Complete operations as the user starts them: write an image to a drive,
//! including unmounting, syncing and verifying.
//!
//! The core only knows streams, the platform layer only knows drives. This
//! crate puts both together in the right order, so that the command line and
//! the graphical interface behave exactly the same.

mod dd;
mod error;

pub use dd::{DdJob, Target, run_dd};
pub use error::{JobError, Result};

use serde::Serialize;
use urbformat_core::progress::Progress;

/// Step of a running job, reported together with its progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Preparing,
    Writing,
    Syncing,
    Verifying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct JobProgress {
    pub phase: Phase,
    pub done: u64,
    pub total: Option<u64>,
}

impl JobProgress {
    fn new(phase: Phase, progress: Progress) -> Self {
        Self { phase, done: progress.done, total: progress.total }
    }

    pub fn fraction(&self) -> Option<f64> {
        Progress { done: self.done, total: self.total }.fraction()
    }
}
