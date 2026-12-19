// SPDX-License-Identifier: GPL-3.0-or-later
//! Operating system specific drive access.
//!
//! Every platform provides the same three operations: list drives, unmount a
//! drive and open it for raw writing. Everything else lives in the core.

mod device;
mod drive_file;
mod error;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;
// Die Auswertung der Windows-Antworten wird auf allen Plattformen getestet.
#[cfg(all(test, not(windows)))]
#[path = "windows/parse.rs"]
mod windows_parse;
#[cfg(all(test, not(target_os = "macos")))]
#[path = "macos/diskutil.rs"]
mod macos_diskutil;

#[cfg(any(target_os = "macos", all(unix, test)))]
mod fd_passing;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
mod unsupported;
#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
use unsupported as imp;

pub use device::{Bus, Device};
pub use drive_file::DriveFile;
pub use error::{Error, Result};

use std::fs::File;

/// Lists all physical drives, including system drives (marked as such).
pub fn list_devices() -> Result<Vec<Device>> {
    imp::list_devices()
}

/// Lists the drives that may be written to.
pub fn list_candidates(include_fixed: bool) -> Result<Vec<Device>> {
    Ok(list_devices()?.into_iter().filter(|d| d.is_candidate(include_fixed)).collect())
}

/// Unmounts all file systems on the drive.
pub fn unmount(device: &Device) -> Result<()> {
    imp::unmount(device)
}

/// Opens the drive for raw reading and writing.
///
/// The drive is looked up again first, so that a stick swapped since the
/// user picked it is never overwritten.
pub fn open_for_write(device: &Device, include_fixed: bool) -> Result<DriveFile> {
    let current = list_devices()?
        .into_iter()
        .find(|d| d.path == device.path)
        .ok_or_else(|| Error::DeviceGone(device.path.display().to_string()))?;
    if !current.same_hardware(device) {
        return Err(Error::DeviceChanged(device.path.display().to_string()));
    }
    if !current.is_candidate(include_fixed) {
        return Err(Error::NotAllowed(device.path.display().to_string()));
    }
    imp::open_for_write(&current)
}

/// Opens a drive for reading only. Any drive may be read, also the system
/// drive, because reading changes nothing.
pub fn open_for_read(device: &Device) -> Result<DriveFile> {
    let current = list_devices()?
        .into_iter()
        .find(|d| d.path == device.path)
        .ok_or_else(|| Error::DeviceGone(device.path.display().to_string()))?;
    if !current.same_hardware(device) {
        return Err(Error::DeviceChanged(device.path.display().to_string()));
    }
    imp::open_for_read(&current)
}

/// Drops cached data of the drive, so that verifying reads from the hardware
/// instead of from memory. Call after syncing.
pub fn drop_caches(file: &File) -> Result<()> {
    imp::drop_caches(file)
}

/// Waits until everything written has reached the drive. Raw drives behave
/// differently from files here: macOS rejects F_FULLFSYNC on them and
/// Windows may answer "incorrect function", although both write through.
pub fn sync_drive(file: &File) -> Result<()> {
    imp::sync_drive(file)
}
