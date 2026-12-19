// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes an image to a drive or into a file, in DD or ISO mode.

use std::path::PathBuf;

use urbformat_core::image::{self, ImageKind};
use urbformat_core::partition::PartitionScheme;
use urbformat_core::progress::Progress;
use urbformat_core::windows::unattend::WindowsOptions;
use urbformat_jobs::{DdJob, FileSystem, IsoJob, Phase};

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
    /// `None` picks the file system from the ISO.
    pub file_system: Option<FileSystem>,
    pub size: Option<u64>,
    pub persistence: Option<u64>,
    pub windows: WindowsOptions,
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
    let target = super::target::resolve(&args.target, args.include_fixed, args.yes)?;
    let name = super::target::name(&target);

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
            let written = urbformat_jobs::run_dd(&job, &crate::interrupt::cancel_token(), &mut on_progress)?;
            display.finish();
            println!("Wrote {} to {name} (DD mode).", format::size(written));
        }
        WriteMode::Iso => {
            let job = IsoJob {
                image: args.image.clone(),
                target,
                scheme: args.scheme,
                file_system: args.file_system,
                label: args.label.clone(),
                verify: args.verify,
                include_fixed: args.include_fixed,
                file_size: args.size,
                windows: args.windows.clone(),
                persistence: args.persistence,
            };
            let report = urbformat_jobs::run_iso(&job, &crate::interrupt::cancel_token(), &mut on_progress)?;
            display.finish();
            let file_system = report.file_system.map_or_else(String::new, |fs| format!("{fs}, "));
            println!("Copied {} to {name} (ISO mode, {file_system}label {}).", format::size(report.written), report.label);
            match (report.uefi_bootable, &report.bios_unsupported) {
                (true, None) => println!("The drive boots via BIOS and UEFI."),
                (true, Some(reason)) => println!("The drive boots via UEFI only: {reason}."),
                (false, None) => println!("The drive boots via BIOS only, the ISO contains no UEFI boot loader."),
                (false, Some(reason)) => {
                    eprintln!("warning: the drive will most likely not boot: no UEFI boot loader, and {reason}")
                }
            }
            if let Some(persistence) = report.persistence {
                println!("Created a persistence partition (label {}), changes in the live system are kept.", persistence.label());
            }
            if report.answer_file {
                println!("Wrote autounattend.xml with the chosen options for Windows Setup.");
            } else if !args.windows.is_empty() {
                eprintln!("warning: the Windows options were ignored, the ISO is no Windows installation medium");
            }
            if !report.patched_files.is_empty() {
                eprintln!("adjusted label or kernel options in: {}", report.patched_files.join(", "));
            }
            if !report.skipped_symlinks.is_empty() {
                eprintln!("left out {} symbolic links, FAT32 and NTFS cannot store them here", report.skipped_symlinks.len());
            }
        }
    }
    Ok(())
}

/// One progress line per phase.
#[derive(Default)]
pub struct PhaseDisplay {
    current: Option<(Phase, ProgressBar)>,
}

impl PhaseDisplay {
    pub fn update(&mut self, phase: Phase, progress: Progress) {
        if self.current.as_ref().map(|(p, _)| *p) != Some(phase) {
            self.finish();
            let label = match phase {
                Phase::Preparing => "Preparing",
                Phase::Formatting => "Formatting",
                Phase::Writing => "Writing",
                Phase::Syncing => "Syncing",
                Phase::Verifying => "Verifying",
                Phase::Reading => "Reading",
                Phase::Probing => "Checking capacity",
                Phase::CheckWriting => "Writing test pattern",
                Phase::CheckReading => "Reading test pattern",
            };
            self.current = Some((phase, ProgressBar::new(label)));
        }
        if let Some((_, bar)) = self.current.as_mut() {
            bar.update(progress);
        }
    }

    pub fn finish(&mut self) {
        if let Some((_, bar)) = self.current.take() {
            bar.finish();
        }
    }
}
