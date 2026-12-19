// SPDX-License-Identifier: GPL-3.0-or-later
//! Formats a drive with one partition, empty or with FreeDOS, the UEFI shell or Grub4DOS.

use std::path::PathBuf;

use urbformat_core::partition::PartitionScheme;
use urbformat_core::progress::Progress;
use urbformat_jobs::{FileSystem, FormatBoot, FormatJob};

use super::write::PhaseDisplay;

pub struct Args {
    pub target: PathBuf,
    pub label: String,
    pub scheme: PartitionScheme,
    pub file_system: FileSystem,
    pub yes: bool,
    pub include_fixed: bool,
    pub size: Option<u64>,
    pub freedos: bool,
    pub uefi_shell: bool,
    pub grub4dos: bool,
    /// FreeDOS keyboard layout or language, e.g. "de"; `None`: US layout.
    pub keyboard: Option<String>,
}

pub fn run(args: &Args) -> super::Result {
    let target = super::target::resolve(&args.target, args.include_fixed, args.yes)?;
    let name = super::target::name(&target);
    let job = FormatJob {
        target,
        scheme: args.scheme,
        label: args.label.clone(),
        file_system: args.file_system,
        include_fixed: args.include_fixed,
        file_size: args.size,
        boot: if args.freedos {
            // Sprachcodes wie "de-AT" werden auf das FreeDOS-Layout abgebildet.
            let keyboard = args.keyboard.as_deref().and_then(urbformat_core::freedos::keyboard_layout);
            FormatBoot::FreeDos { keyboard: keyboard.map(str::to_string) }
        } else if args.uefi_shell {
            FormatBoot::UefiShell
        } else if args.grub4dos {
            FormatBoot::Grub4Dos
        } else {
            FormatBoot::None
        },
    };
    let mut display = PhaseDisplay::default();
    let label = urbformat_jobs::run_format(&job, &crate::interrupt::cancel_token(), &mut |p| {
        display.update(p.phase, Progress { done: p.done, total: p.total })
    })?;
    display.finish();
    let extra = match (args.freedos, args.uefi_shell, args.grub4dos) {
        (true, ..) => " and FreeDOS".to_string(),
        (_, true, _) => format!(" and the UEFI shell {}", urbformat_core::uefi_shell::VERSION),
        (.., true) => format!(" and Grub4DOS {}", urbformat_core::grub4dos::VERSION),
        _ => String::new(),
    };
    println!("Formatted {name} with {}{extra}, label {label}.", args.file_system);
    Ok(())
}
