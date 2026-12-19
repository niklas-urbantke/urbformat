// SPDX-License-Identifier: GPL-3.0-or-later
//! Command line interface of urbformat.

mod commands;
mod format;
mod interrupt;
mod progress_bar;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(name = "urbformat", version, about = "Create bootable USB drives")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List drives that can be written to
    List {
        /// Also show fixed drives, external hard disks and system drives
        #[arg(long)]
        all: bool,
    },
    /// Show what kind of image a file contains
    Inspect { image: PathBuf },
    /// Compute checksums of a file
    Hash {
        file: PathBuf,
        /// Algorithms, comma separated (md5, sha1, sha256, sha512). Default: all
        #[arg(short, long, value_delimiter = ',')]
        algorithm: Vec<String>,
    },
    /// Save a drive as a raw image file (DD image)
    Backup {
        /// Drive to read, e.g. /dev/sdb
        drive: PathBuf,
        /// Image file to create; .vhd gives a fixed VHD, .vhdx a dynamic VHDX without empty blocks
        output: PathBuf,
        /// Read only the first part of the drive, e.g. 256M
        #[arg(long, value_parser = parse_size)]
        length: Option<u64>,
    },
    /// Check a drive for bad blocks and fake capacity (destroys all data)
    Check {
        /// Drive, e.g. /dev/sdb
        drive: PathBuf,
        /// Number of passes, each with a different test pattern
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=4))]
        passes: u32,
        /// Test only the first bytes, e.g. 4G (the capacity check always covers the whole drive)
        #[arg(long, value_parser = parse_size)]
        length: Option<u64>,
        /// Do not ask for confirmation
        #[arg(long)]
        yes: bool,
        /// Allow fixed drives and external hard disks
        #[arg(long)]
        include_fixed: bool,
    },
    /// Format a drive with one FAT32 partition, empty or with FreeDOS
    Format {
        /// Drive (e.g. /dev/sdb) or image file
        target: PathBuf,
        /// Volume label, at most 11 characters on FAT32 and exFAT, 32 on NTFS
        #[arg(long, default_value = "USB")]
        label: String,
        #[arg(long, value_enum, default_value_t = Scheme::Mbr)]
        scheme: Scheme,
        /// File system of the partition
        #[arg(long = "fs", value_enum, default_value_t = FormatFileSystem::Fat32)]
        file_system: FormatFileSystem,
        /// Do not ask for confirmation
        #[arg(long)]
        yes: bool,
        /// Allow fixed drives and external hard disks as target
        #[arg(long)]
        include_fixed: bool,
        /// Size of a new image file, e.g. 8G or 512M
        #[arg(long, value_parser = parse_size)]
        size: Option<u64>,
        /// Make the drive boot FreeDOS (BIOS only, needs --scheme mbr)
        #[arg(long, conflicts_with_all = ["uefi_shell", "grub4dos"])]
        freedos: bool,
        /// Make the drive boot the UEFI shell (UEFI only, FAT32)
        #[arg(long, conflicts_with = "grub4dos")]
        uefi_shell: bool,
        /// Install Grub4DOS (BIOS only, FAT32 or NTFS, needs --scheme mbr)
        #[arg(long)]
        grub4dos: bool,
        /// Keyboard layout for FreeDOS as language code, e.g. de or fr (default: US)
        #[arg(long, requires = "freedos")]
        keyboard: Option<String>,
    },
    /// Write an image to a drive or image file
    Write {
        image: PathBuf,
        /// Drive (e.g. /dev/sdb) or output file
        target: PathBuf,
        /// Read the data back and compare it with the image
        #[arg(long)]
        verify: bool,
        /// Do not ask for confirmation
        #[arg(long)]
        yes: bool,
        /// Allow fixed drives and external hard disks as target
        #[arg(long)]
        include_fixed: bool,
        /// Write even if the image does not look suitable for DD mode
        #[arg(long)]
        force: bool,
        /// How to write: auto picks DD mode for hybrid ISOs and disk images,
        /// ISO mode for other ISOs
        #[arg(long, value_enum, default_value_t = Mode::Auto)]
        mode: Mode,
        /// Partition scheme in ISO mode
        #[arg(long, value_enum, default_value_t = Scheme::Mbr)]
        scheme: Scheme,
        /// Volume label in ISO mode (default: label of the ISO)
        #[arg(long)]
        label: Option<String>,
        /// File system in ISO mode: auto picks NTFS for Windows ISOs and files
        /// over 4 GB, FAT32 otherwise
        #[arg(long = "fs", value_enum, default_value_t = FileSystem::Auto)]
        file_system: FileSystem,
        /// Size of a new image file in ISO mode, e.g. 8G or 512M
        #[arg(long, value_parser = parse_size)]
        size: Option<u64>,
        /// Size of a persistence partition for Ubuntu or Debian live systems, e.g. 4G
        #[arg(long, value_parser = parse_size)]
        persistence: Option<u64>,
        #[command(flatten)]
        windows: WindowsArgs,
    },
}

/// Choices for Windows Setup, written as autounattend.xml onto Windows media.
#[derive(clap::Args)]
struct WindowsArgs {
    /// Windows: install without TPM 2.0, Secure Boot and 4 GB of RAM
    #[arg(long)]
    win_skip_hardware_check: bool,
    /// Windows: set up without Microsoft account and internet connection
    #[arg(long)]
    win_skip_online_account: bool,
    /// Windows: create this local account (password is set at first sign-in)
    #[arg(long, value_name = "NAME")]
    win_local_account: Option<String>,
    /// Windows: language and region, e.g. de-DE
    #[arg(long, value_name = "LOCALE")]
    win_locale: Option<String>,
    /// Windows: answer the privacy questions with no
    #[arg(long)]
    win_no_data_collection: bool,
    /// Windows: no automatic BitLocker device encryption
    #[arg(long)]
    win_no_device_encryption: bool,
}

impl From<WindowsArgs> for urbformat_core::windows::unattend::WindowsOptions {
    fn from(args: WindowsArgs) -> Self {
        Self {
            skip_hardware_check: args.win_skip_hardware_check,
            skip_online_account: args.win_skip_online_account,
            local_account: args.win_local_account,
            locale: args.win_locale,
            no_data_collection: args.win_no_data_collection,
            no_device_encryption: args.win_no_device_encryption,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Mode {
    Auto,
    Dd,
    Iso,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum FileSystem {
    Auto,
    Fat32,
    Ntfs,
    Exfat,
}

/// File systems for `format`: no automatic choice, there is nothing to look at.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum FormatFileSystem {
    Fat32,
    Ntfs,
    Exfat,
    Ext2,
    Ext3,
    Ext4,
}

impl From<FormatFileSystem> for urbformat_jobs::FileSystem {
    fn from(file_system: FormatFileSystem) -> Self {
        match file_system {
            FormatFileSystem::Fat32 => urbformat_jobs::FileSystem::Fat32,
            FormatFileSystem::Ntfs => urbformat_jobs::FileSystem::Ntfs,
            FormatFileSystem::Exfat => urbformat_jobs::FileSystem::Exfat,
            FormatFileSystem::Ext2 => urbformat_jobs::FileSystem::Ext2,
            FormatFileSystem::Ext3 => urbformat_jobs::FileSystem::Ext3,
            FormatFileSystem::Ext4 => urbformat_jobs::FileSystem::Ext4,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Scheme {
    Mbr,
    Gpt,
}

impl From<Scheme> for urbformat_core::partition::PartitionScheme {
    fn from(scheme: Scheme) -> Self {
        match scheme {
            Scheme::Mbr => Self::Mbr,
            Scheme::Gpt => Self::Gpt,
        }
    }
}

/// Size with optional suffix K, M, G or T (powers of 1024).
fn parse_size(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let (number, factor) = match text.chars().last().map(|c| c.to_ascii_uppercase()) {
        Some('K') => (&text[..text.len() - 1], 1u64 << 10),
        Some('M') => (&text[..text.len() - 1], 1 << 20),
        Some('G') => (&text[..text.len() - 1], 1 << 30),
        Some('T') => (&text[..text.len() - 1], 1 << 40),
        _ => (text, 1),
    };
    number.parse::<u64>().ok().and_then(|n| n.checked_mul(factor)).ok_or_else(|| format!("invalid size: {text}"))
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::List { all } => commands::list::run(all),
        Command::Inspect { image } => commands::inspect::run(&image),
        Command::Hash { file, algorithm } => commands::hash::run(&file, &algorithm),
        Command::Backup { drive, output, length } => commands::backup::run(&drive, &output, length),
        Command::Check { drive, passes, length, yes, include_fixed } => {
            commands::check::run(&commands::check::Args { drive, passes, length, yes, include_fixed })
        }
        Command::Format { target, label, scheme, file_system, yes, include_fixed, size, freedos, uefi_shell, grub4dos, keyboard } => {
            commands::format::run(&commands::format::Args {
                target,
                label,
                scheme: scheme.into(),
                file_system: file_system.into(),
                yes,
                include_fixed,
                size,
                freedos,
                uefi_shell,
                grub4dos,
                keyboard,
            })
        }
        Command::Write { image, target, verify, yes, include_fixed, force, mode, scheme, label, file_system, size, persistence, windows } => {
            let file_system = match file_system {
                FileSystem::Auto => None,
                FileSystem::Fat32 => Some(urbformat_jobs::FileSystem::Fat32),
                FileSystem::Ntfs => Some(urbformat_jobs::FileSystem::Ntfs),
                FileSystem::Exfat => Some(urbformat_jobs::FileSystem::Exfat),
            };
            let mode = match mode {
                Mode::Auto => None,
                Mode::Dd => Some(commands::write::WriteMode::Dd),
                Mode::Iso => Some(commands::write::WriteMode::Iso),
            };
            commands::write::run(&commands::write::Args {
                image,
                target,
                verify,
                yes,
                include_fixed,
                force,
                mode,
                scheme: scheme.into(),
                label,
                file_system,
                size,
                persistence,
                windows: windows.into(),
            })
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) if interrupt::was_interrupted() => {
            eprintln!("Cancelled. A drive or file that was being written is incomplete.");
            ExitCode::from(interrupt::EXIT_INTERRUPTED)
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes_with_suffix() {
        assert_eq!(parse_size("512M"), Ok(512 << 20));
        assert_eq!(parse_size("8g"), Ok(8 << 30));
        assert_eq!(parse_size("4096"), Ok(4096));
        assert!(parse_size("zwölf").is_err());
    }
}
