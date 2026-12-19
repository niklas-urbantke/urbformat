// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes an image to a drive or into a file, in DD or ISO mode.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use urbformat_core::image::{self, ImageKind};
use urbformat_core::partition::PartitionScheme;
use urbformat_core::progress::{CancelToken, Progress};
use urbformat_jobs::{DdJob, IsoJob, Phase, Target};
use urbformat_platform::Device;

use crate::format;
use crate::progress_bar::ProgressBar;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    Dd,
    Iso,
}

pub struct Args {
    pub image: PathBuf,
    pub target: PathBuf,
    pub verify: bool,
    pub yes: bool,
    pub include_fixed: bool,
    pub force: bool,
    /// `None` picks the mode from the image.
    pub mode: Option<WriteMode>,
    pub scheme: PartitionScheme,
    pub label: Option<String>,
    pub size: Option<u64>,
}

/// Hybrid ISOs and disk images are written 1:1, because ISO mode cannot yet
/// make them bootable on BIOS systems. Other ISOs need ISO mode.
fn default_mode(kind: &ImageKind) -> WriteMode {
    match kind {
        ImageKind::Iso(info) if info.hybrid.is_none() => WriteMode::Iso,
        _ => WriteMode::Dd,
    }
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

    let mode = match args.mode {
        Some(mode) => mode,
        None => default_mode(&image::inspect(&args.image)?.kind),
    };
    let mut display = PhaseDisplay::default();
    let mut on_progress = |p: urbformat_jobs::JobProgress| display.update(p.phase, Progress { done: p.done, total: p.total });
    match mode {
        WriteMode::Dd => {
            let job = DdJob {
                image: args.image.clone(),
                target,
                verify: args.verify,
                include_fixed: args.include_fixed,
                force: args.force,
            };
            let written = urbformat_jobs::run_dd(&job, &CancelToken::new(), &mut on_progress)?;
            display.finish();
            println!("Wrote {} to {name} (DD mode).", format::size(written));
        }
        WriteMode::Iso => {
            let job = IsoJob {
                image: args.image.clone(),
                target,
                scheme: args.scheme,
                label: args.label.clone(),
                verify: args.verify,
                include_fixed: args.include_fixed,
                file_size: args.size,
            };
            let report = urbformat_jobs::run_iso(&job, &CancelToken::new(), &mut on_progress)?;
            display.finish();
            println!("Copied {} to {name} (ISO mode, label {}).", format::size(report.written), report.label);
            if !report.uefi_bootable {
                eprintln!("warning: the ISO contains no UEFI boot loader, the drive will most likely not boot");
            }
            if !report.patched_files.is_empty() {
                eprintln!("adjusted the label in: {}", report.patched_files.join(", "));
            }
            if !report.skipped_symlinks.is_empty() {
                eprintln!("left out {} symbolic links, FAT32 cannot store them", report.skipped_symlinks.len());
            }
        }
    }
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
                Phase::Formatting => "Formatting",
                Phase::Writing => "Writing",
                Phase::Syncing => "Syncing",
                Phase::Verifying => "Verifying",
                Phase::Reading => "Reading",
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
