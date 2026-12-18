// SPDX-License-Identifier: GPL-3.0-or-later
//! DD mode: writes an image 1:1 to a drive or into a file.

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use urbformat_core::image;
use urbformat_core::progress::CancelToken;
use urbformat_core::source::ImageSource;
use urbformat_core::write::{self as dd, WriteOptions};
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
    let info = image::inspect(&args.image)?;
    if !info.suits_dd_mode() {
        if !args.force {
            return Err("the image does not look suitable for DD mode and would most likely not boot \
                        (use --force to write it anyway)"
                .into());
        }
        eprintln!("warning: the image does not look suitable for DD mode");
    }

    if is_device_path(&args.target) {
        write_to_device(args)
    } else {
        write_to_file(args)
    }
}

fn write_to_device(args: &Args) -> super::Result {
    let device = urbformat_platform::list_devices()?
        .into_iter()
        .find(|d| d.path == args.target)
        .ok_or_else(|| format!("{} is not a known drive", args.target.display()))?;
    if !device.is_candidate(args.include_fixed) {
        let reason = if device.is_system { "it holds the running system" } else { "it is a fixed drive or external hard disk (see --include-fixed)" };
        return Err(format!("refusing to write to {}: {reason}", device.display_name()).into());
    }

    if !args.yes && !confirm(&device)? {
        return Err("cancelled".into());
    }

    if !device.mountpoints.is_empty() {
        urbformat_platform::unmount(&device)?;
    }
    let mut file = urbformat_platform::open_for_write(&device, args.include_fixed)?;
    let options = WriteOptions { capacity: Some(device.size), sector_size: Some(device.sector_size), wipe_tail: true };
    let written = write(&args.image, &mut file, &options)?;

    let mut bar = ProgressBar::new("Syncing");
    bar.update(urbformat_core::progress::Progress { done: 0, total: None });
    file.sync_all()?;
    bar.finish();

    if args.verify {
        urbformat_platform::drop_caches(&file)?;
        verify(&args.image, &mut file, written)?;
    }
    println!("Wrote {} to {}.", format::size(written), device.display_name());
    Ok(())
}

fn write_to_file(args: &Args) -> super::Result {
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&args.target)?;
    let written = write(&args.image, &mut file, &WriteOptions::default())?;
    file.sync_all()?;
    if args.verify {
        verify(&args.image, &mut file, written)?;
    }
    println!("Wrote {} to {}.", format::size(written), args.target.display());
    Ok(())
}

fn write(image: &Path, target: &mut File, options: &WriteOptions) -> Result<u64, Box<dyn std::error::Error>> {
    let mut source = ImageSource::open(image)?;
    let mut bar = ProgressBar::new("Writing");
    let written = dd::write_image(&mut source, target, options, &CancelToken::new(), &mut |p| bar.update(p))?;
    bar.finish();
    Ok(written)
}

fn verify(image: &Path, target: &mut File, length: u64) -> super::Result {
    let mut bar = ProgressBar::new("Verifying");
    dd::verify_image(image, target, length, &CancelToken::new(), &mut |p| bar.update(p))?;
    bar.finish();
    Ok(())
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
