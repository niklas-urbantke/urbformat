// SPDX-License-Identifier: GPL-3.0-or-later
//! DD mode: writes an image 1:1 to a drive or into a file.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use urbformat_core::progress::{CancelToken, Progress};
use urbformat_jobs::{DdJob, Phase, Target};
use urbformat_platform::Device;

use crate::format;
use crate::progress_bar::ProgressBar;

pub struct Args {
    pub image: PathBuf,
    pub target: PathBuf,
    pub verify: bool,
    pub yes: bool,
    pub include_fixed: bool,
    pub force: bool,
}

pub fn run(args: &Args) -> super::Result {
    let target = if is_device_path(&args.target) {
        let device = urbformat_platform::list_devices()?
            .into_iter()
            .find(|d| d.path == args.target)
            .ok_or_else(|| format!("{} is not a known drive", args.target.display()))?;
        if device.is_candidate(args.include_fixed) && !args.yes && !confirm(&device)? {
            return Err("cancelled".into());
        }
        Target::Device(device)
    } else {
        Target::File(args.target.clone())
    };
    let name = match &target {
        Target::Device(device) => device.display_name(),
        Target::File(path) => path.display().to_string(),
    };

    let job = DdJob {
        image: args.image.clone(),
        target,
        verify: args.verify,
        include_fixed: args.include_fixed,
        force: args.force,
    };
    let mut display = PhaseDisplay::default();
    let written = urbformat_jobs::run_dd(&job, &CancelToken::new(), &mut |p| {
        display.update(p.phase, Progress { done: p.done, total: p.total })
    })?;
    display.finish();
    println!("Wrote {} to {name}.", format::size(written));
    Ok(())
}

/// One progress line per phase.
#[derive(Default)]
struct PhaseDisplay {
    current: Option<(Phase, ProgressBar)>,
}

impl PhaseDisplay {
    fn update(&mut self, phase: Phase, progress: Progress) {
        if self.current.as_ref().map(|(p, _)| *p) != Some(phase) {
            self.finish();
            let label = match phase {
                Phase::Preparing => "Preparing",
                Phase::Writing => "Writing",
                Phase::Syncing => "Syncing",
                Phase::Verifying => "Verifying",
            };
            self.current = Some((phase, ProgressBar::new(label)));
        }
        if let Some((_, bar)) = self.current.as_mut() {
            bar.update(progress);
        }
    }

    fn finish(&mut self) {
        if let Some((_, bar)) = self.current.take() {
            bar.finish();
        }
    }
}

fn confirm(device: &Device) -> io::Result<bool> {
    eprintln!("All data on {} ({}) will be destroyed.", device.display_name(), format::size(device.size));
    for mountpoint in &device.mountpoints {
        eprintln!("  mounted at {}", mountpoint.display());
    }
    eprint!("Type YES to continue: ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    Ok(answer.trim() == "YES")
}

/// Drive paths are recognised by their prefix, everything else is a file.
fn is_device_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with("/dev/") || text.starts_with(r"\\.\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_drive_paths() {
        assert!(is_device_path(Path::new("/dev/sdb")));
        assert!(is_device_path(Path::new(r"\\.\PhysicalDrive2")));
        assert!(!is_device_path(Path::new("out.img")));
        assert!(!is_device_path(Path::new("/home/user/dev/out.img")));
    }
}
