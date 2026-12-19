// SPDX-License-Identifier: GPL-3.0-or-later
//! macOS drive access through diskutil and authopen.
//!
//! Writing goes to the raw device `/dev/rdiskN`, which is much faster than
//! the buffered `/dev/diskN`. Without root rights, authopen asks for the
//! administrator password and hands over the opened device.

pub(crate) mod diskutil;

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::fd_passing::receive_fd;
use crate::{Device, DriveFile, Error, Result};

const DISKUTIL: &str = "/usr/sbin/diskutil";
const AUTHOPEN: &str = "/usr/libexec/authopen";

fn diskutil(args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new(DISKUTIL).args(args).output()?;
    if !output.status.success() {
        return Err(Error::Io(std::io::Error::other(format!(
            "diskutil {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))));
    }
    Ok(output.stdout)
}

pub fn list_devices() -> Result<Vec<Device>> {
    // Ohne Filter "physical", damit auch Disk-Images erscheinen (z. B. für Tests);
    // synthetisierte APFS-Container werden unten aussortiert.
    let (disks, mut mounts) = diskutil::disk_list(&diskutil(&["list", "-plist"])?);
    let system: HashSet<String> = diskutil(&["info", "-plist", "/"])
        .map(|xml| diskutil::system_disks(&xml).into_iter().collect())
        .unwrap_or_default();
    let mut devices = Vec::new();
    for disk in disks {
        let Ok(xml) = diskutil(&["info", "-plist", &disk]) else { continue };
        let Some(info) = diskutil::disk_info(&xml).filter(|info| !info.synthesized) else { continue };
        devices.push(Device {
            path: PathBuf::from(format!("/dev/{}", info.identifier)),
            vendor: String::new(),
            model: info.name,
            serial: String::new(),
            size: info.size,
            sector_size: info.block_size,
            removable: info.removable,
            bus: info.bus,
            mountpoints: mounts.remove(&disk).unwrap_or_default(),
            is_system: system.contains(&disk),
        });
    }
    Ok(devices)
}

pub fn unmount(device: &Device) -> Result<()> {
    let path = device.path.display().to_string();
    diskutil(&["unmountDisk", &path]).map(|_| ()).map_err(|error| Error::Unmount { path, reason: error.to_string() })
}

/// `/dev/disk4` becomes `/dev/rdisk4`.
fn raw_path(device: &Device) -> String {
    device.path.display().to_string().replacen("/dev/disk", "/dev/rdisk", 1)
}

fn running_as_root() -> bool {
    // SAFETY: geteuid hat keine Vorbedingungen.
    unsafe { libc::geteuid() == 0 }
}

/// Opens `path` with administrator rights through authopen.
fn authopen(path: &str, flags: libc::c_int) -> Result<File> {
    let (ours, theirs) = UnixStream::pair()?;
    let mut child = Command::new(AUTHOPEN)
        .arg("-stdoutpipe")
        .arg("-o")
        .arg(flags.to_string())
        .arg(path)
        .stdout(Stdio::from(OwnedFd::from(theirs)))
        .spawn()?;
    let fd = receive_fd(&ours);
    let status = child.wait()?;
    match fd? {
        Some(fd) if status.success() => Ok(File::from(fd)),
        _ => Err(Error::PermissionDenied(path.to_string())),
    }
}

fn open_raw(device: &Device, flags: libc::c_int, write: bool) -> Result<File> {
    let path = raw_path(device);
    if running_as_root() {
        return OpenOptions::new()
            .read(true)
            .write(write)
            .custom_flags(flags & !(libc::O_RDWR | libc::O_RDONLY | libc::O_WRONLY))
            .open(&path)
            .map_err(|error| match error.raw_os_error() {
                Some(libc::EBUSY) => Error::Busy(path.clone()),
                Some(libc::EACCES) | Some(libc::EPERM) => Error::PermissionDenied(path.clone()),
                _ => Error::Io(error),
            });
    }
    authopen(&path, flags)
}

pub fn open_for_write(device: &Device) -> Result<DriveFile> {
    open_raw(device, libc::O_RDWR | libc::O_EXLOCK, true).map(DriveFile::new)
}

pub fn open_for_read(device: &Device) -> Result<DriveFile> {
    open_raw(device, libc::O_RDONLY, false).map(DriveFile::new)
}

pub fn sync_drive(file: &File) -> Result<()> {
    // File::sync_all nutzt unter macOS F_FULLFSYNC, das rohe Geräte ablehnen.
    // SAFETY: Der Deskriptor gehört zu einer offenen Datei.
    if unsafe { libc::fsync(file.as_raw_fd()) } == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENOTTY) | Some(libc::EINVAL) | Some(libc::ENOTSUP) => Ok(()),
        _ => Err(Error::Io(error)),
    }
}

pub fn drop_caches(file: &File) -> Result<()> {
    // Das rohe Gerät ist ohnehin ungepuffert, F_NOCACHE schadet aber nicht.
    // SAFETY: Der Deskriptor gehört zu einer offenen Datei.
    unsafe { libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1) };
    Ok(())
}
