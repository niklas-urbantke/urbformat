// SPDX-License-Identifier: GPL-3.0-or-later
//! Formats a drive with one empty FAT32 partition.

use std::path::PathBuf;

use urbformat_core::partition::PartitionScheme;
use urbformat_core::progress::{CancelToken, Progress};
use urbformat_jobs::FormatJob;

use super::write::PhaseDisplay;

pub struct Args {
    pub target: PathBuf,
    pub label: String,
    pub scheme: PartitionScheme,
    pub yes: bool,
    pub include_fixed: bool,
    pub size: Option<u64>,
}

pub fn run(args: &Args) -> super::Result {
    let target = super::target::resolve(&args.target, args.include_fixed, args.yes)?;
    let name = super::target::name(&target);
    let job = FormatJob {
        target,
        scheme: args.scheme,
        label: args.label.clone(),
        include_fixed: args.include_fixed,
        file_size: args.size,
    };
    let mut display = PhaseDisplay::default();
    let label = urbformat_jobs::run_format(&job, &CancelToken::new(), &mut |p| {
        display.update(p.phase, Progress { done: p.done, total: p.total })
    })?;
    display.finish();
    println!("Formatted {name} with FAT32, label {label}.");
    Ok(())
}
