// SPDX-License-Identifier: GPL-3.0-or-later
//! Stand-in for Windows and macOS until their drive access is implemented.

use std::fs::File;

use crate::{Device, DriveFile, Error, Result};

pub fn list_devices() -> Result<Vec<Device>> {
    Err(Error::Unsupported("listing drives"))
}

pub fn unmount(_device: &Device) -> Result<()> {
    Err(Error::Unsupported("unmounting drives"))
}

pub fn open_for_write(_device: &Device) -> Result<DriveFile> {
    Err(Error::Unsupported("writing to drives"))
}

pub fn open_for_read(_device: &Device) -> Result<DriveFile> {
    Err(Error::Unsupported("reading drives"))
}

pub fn sync_drive(file: &File) -> Result<()> {
    file.sync_all().map_err(Error::Io)
}

pub fn drop_caches(_file: &File) -> Result<()> {
    Ok(())
}
