// SPDX-License-Identifier: GPL-3.0-or-later
//! Saves a drive as a raw image file, or by the name's ending as fixed VHD (.vhd) or dynamic VHDX (.vhdx).

use std::path::Path;

use urbformat_core::progress::Progress;
use urbformat_jobs::{BackupFormat, BackupJob};

use crate::format;
use crate::progress_bar::ProgressBar;

pub fn run(drive: &Path, output: &Path, length: Option<u64>) -> super::Result {
    let device = urbformat_platform::list_devices()?
        .into_iter()
        .find(|d| d.path == drive)
        .ok_or_else(|| format!("{} is not a known drive", drive.display()))?;
    let format = BackupFormat::from_path(output);
    let job = BackupJob { device: device.clone(), output: output.to_path_buf(), length, format };
    let mut bar = ProgressBar::new("Reading");
    let saved = urbformat_jobs::run_backup(&job, &crate::interrupt::cancel_token(), &mut |p| bar.update(Progress { done: p.done, total: p.total }))?;
    bar.finish();
    println!("Saved {} of {} to {}.", format::size(saved), device.display_name(), output.display());
    Ok(())
}
