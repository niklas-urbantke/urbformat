// SPDX-License-Identifier: GPL-3.0-or-later
//! Linux drive access via sysfs, procfs and block device nodes.

mod mounts;
mod sysfs;
mod udisks;

use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::{Device, DriveFile, Error, Result};

pub fn list_devices() -> Result<Vec<Device>> {
    let mounts = mounts::parse_mountinfo(&fs::read_to_string("/proc/self/mountinfo")?);
    let swaps = mounts::parse_swaps(&fs::read_to_string("/proc/swaps").unwrap_or_default());
    Ok(sysfs::scan(Path::new("/sys/block"), &mounts, &swaps, &resolve_kernel_name))
}

pub fn unmount(device: &Device) -> Result<()> {
    if running_as_root() {
        return unmount_directly(device);
    }
    // Ohne Root-Rechte hängt udisks2 aus, zuerst die Partitionen, dann das Laufwerk selbst.
    let disk = kernel_name(device)?;
    for partition in sysfs::partitions(Path::new("/sys/block"), &disk) {
        udisks::unmount(&partition)?;
    }
    udisks::unmount(&disk)
}

fn unmount_directly(device: &Device) -> Result<()> {
    // Tiefste Einhängepunkte zuerst, sonst blockieren verschachtelte Mounts.
    let mut mountpoints = device.mountpoints.clone();
    mountpoints.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for mountpoint in mountpoints {
        let path = CString::new(mountpoint.as_os_str().as_bytes()).map_err(|_| Error::Unmount {
            path: mountpoint.display().to_string(),
            reason: "invalid path".into(),
        })?;
        // SAFETY: `path` ist ein gültiger, nullterminierter C-String.
        if unsafe { libc::umount2(path.as_ptr(), 0) } != 0 {
            return Err(Error::Unmount {
                path: mountpoint.display().to_string(),
                reason: std::io::Error::last_os_error().to_string(),
            });
        }
    }
    Ok(())
}

pub fn open_for_write(device: &Device) -> Result<DriveFile> {
    if !running_as_root() && udisks::available() {
        return udisks::open_device(&kernel_name(device)?).map(DriveFile::new);
    }
    open_directly(device).map(DriveFile::new)
}

pub fn open_for_read(device: &Device) -> Result<DriveFile> {
    if !running_as_root() && udisks::available() {
        return udisks::open_device_read_only(&kernel_name(device)?).map(DriveFile::new);
    }
    let path = device.path.display().to_string();
    File::open(&device.path).map(DriveFile::new).map_err(|error| match error.raw_os_error() {
        Some(libc::EACCES) | Some(libc::EPERM) => Error::PermissionDenied(path),
        _ => Error::Io(error),
    })
}

fn running_as_root() -> bool {
    // SAFETY: geteuid hat keine Vorbedingungen und kann nicht fehlschlagen.
    unsafe { libc::geteuid() == 0 }
}

/// Kernel name of the drive, e.g. `sde` for `/dev/sde`.
fn kernel_name(device: &Device) -> Result<String> {
    device
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| Error::DeviceGone(device.path.display().to_string()))
}

fn open_directly(device: &Device) -> Result<File> {
    // O_EXCL auf einem Blockgerät schlägt fehl, solange es eingehängt oder
    // anderweitig in Benutzung ist. Das ist die letzte Schutzschicht.
    let path = device.path.display().to_string();
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_EXCL | libc::O_CLOEXEC)
        .open(&device.path)
        .map_err(|error| match error.raw_os_error() {
            Some(libc::EACCES) | Some(libc::EPERM) => Error::PermissionDenied(path),
            Some(libc::EBUSY) => Error::Busy(path),
            _ => Error::Io(error),
        })
}

pub fn sync_drive(file: &File) -> Result<()> {
    file.sync_all().map_err(Error::Io)
}

pub fn drop_caches(file: &File) -> Result<()> {
    // SAFETY: Der Dateideskriptor gehört zu einer offenen Datei.
    let result = unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    if result != 0 {
        return Err(Error::Io(std::io::Error::from_raw_os_error(result)));
    }
    Ok(())
}

/// Maps a device path like `/dev/mapper/root` to its kernel name (`dm-0`).
fn resolve_kernel_name(source: &str) -> Option<String> {
    if !source.starts_with("/dev/") {
        return None;
    }
    let resolved = fs::canonicalize(source).ok()?;
    Some(resolved.file_name()?.to_string_lossy().into_owned())
}
