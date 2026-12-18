// SPDX-License-Identifier: GPL-3.0-or-later
//! Command line interface of urbformat.

mod commands;
mod format;
mod progress_bar;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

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
    /// Write an image 1:1 to a drive or file (DD mode)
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
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::List { all } => commands::list::run(all),
        Command::Inspect { image } => commands::inspect::run(&image),
        Command::Hash { file, algorithm } => commands::hash::run(&file, &algorithm),
        Command::Write { image, target, verify, yes, include_fixed, force } => {
            commands::write::run(&commands::write::Args { image, target, verify, yes, include_fixed, force })
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
