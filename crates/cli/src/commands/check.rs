// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks a drive for bad blocks and fake capacity.

use std::path::PathBuf;

use urbformat_core::progress::{CancelToken, Progress};
use urbformat_core::surface::SurfaceReport;
use urbformat_jobs::CheckJob;

use super::write::PhaseDisplay;
use crate::format;

pub struct Args {
    pub drive: PathBuf,
    pub passes: u32,
    pub length: Option<u64>,
    pub yes: bool,
    pub include_fixed: bool,
}

pub fn run(args: &Args) -> super::Result {
    let target = super::target::resolve(&args.drive, args.include_fixed, args.yes)?;
    let name = super::target::name(&target);
    let job = CheckJob { target, passes: args.passes, length: args.length, include_fixed: args.include_fixed };
    let mut display = PhaseDisplay::default();
    let report = urbformat_jobs::run_check(&job, &CancelToken::new(), &mut |p| {
        display.update(p.phase, Progress { done: p.done, total: p.total })
    })?;
    display.finish();
    println!("{}", summary(&name, &report));
    if report.bad_sectors > 0 || report.usable_size.is_some() {
        return Err("the drive has errors".into());
    }
    Ok(())
}

fn summary(name: &str, report: &SurfaceReport) -> String {
    let mut text = format!(
        "Checked {} of {name} in {} pass(es): {} bad sector(s).",
        format::size(report.tested),
        report.passes,
        report.bad_sectors
    );
    if let Some(first) = report.first_bad {
        text.push_str(&format!(" First error at {}.", format::size(first)));
    }
    if let Some(usable) = report.usable_size {
        text.push_str(&format!(
            "\nThe drive is most likely fake: only about {} seem to be usable.",
            format::size(usable)
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarises_fake_drive() {
        let report = SurfaceReport {
            tested: 64_000_000_000,
            passes: 1,
            bad_sectors: 10,
            first_bad: Some(8_000_000_000),
            usable_size: Some(8_000_000_000),
        };
        let text = summary("Stick", &report);
        assert!(text.contains("10 bad sector(s)"));
        assert!(text.contains("most likely fake"));
    }
}
