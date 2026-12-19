// SPDX-License-Identifier: GPL-3.0-or-later
//! Drive access through udisks2.
//!
//! udisks2 runs as root and hands out file descriptors for block devices after
//! asking polkit. That way urbformat itself never needs root rights: the user
//! confirms once with their password, as in GNOME Disks or Fedora Media Writer.

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::OwnedFd;

use zbus::blocking::Connection;
use zbus::zvariant::{self, OwnedObjectPath, Value};

use crate::{Error, Result};

const SERVICE: &str = "org.freedesktop.UDisks2";
const BLOCK_INTERFACE: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM_INTERFACE: &str = "org.freedesktop.UDisks2.Filesystem";

/// Object path of a block device, e.g. `sde1` becomes `/org/freedesktop/UDisks2/block_devices/sde1`.
fn object_path(kernel_name: &str) -> Result<OwnedObjectPath> {
    // udisks kodiert alle Zeichen außer Buchstaben und Ziffern als _xx (hexadezimal).
    let escaped: String = kernel_name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("_{b:02x}") })
        .collect();
    OwnedObjectPath::try_from(format!("/org/freedesktop/UDisks2/block_devices/{escaped}"))
        .map_err(|e| Error::Io(std::io::Error::other(e.to_string())))
}

fn connect() -> Result<Connection> {
    Connection::system().map_err(|e| udisks_error("connect to the system bus", e))
}

fn udisks_error(action: &str, error: zbus::Error) -> Error {
    let text = error.to_string();
    if text.contains("NotAuthorized") || text.contains("NotAuthorizedDismissed") {
        Error::PermissionDenied(format!("{action} (authorization was refused)"))
    } else if text.contains("DeviceBusy") || text.contains("Device or resource busy") {
        Error::Busy(action.to_string())
    } else {
        Error::Io(std::io::Error::other(format!("udisks2 could not {action}: {text}")))
    }
}

/// Unmounts a file system. A partition that is not mounted is no error.
pub fn unmount(kernel_name: &str) -> Result<()> {
    let connection = connect()?;
    let options: HashMap<&str, Value> = HashMap::new();
    let result = connection.call_method(
        Some(SERVICE),
        object_path(kernel_name)?,
        Some(FILESYSTEM_INTERFACE),
        "Unmount",
        &(options,),
    );
    match result {
        Ok(_) => Ok(()),
        Err(error) => {
            let text = error.to_string();
            // Kein Dateisystem oder nicht eingehängt: dann gibt es nichts zu tun.
            if text.contains("NotMounted") || text.contains("UnknownMethod") || text.contains("No such interface") {
                Ok(())
            } else {
                Err(Error::Unmount { path: format!("/dev/{kernel_name}"), reason: text })
            }
        }
    }
}

/// Opens the whole drive for reading and writing with exclusive access.
pub fn open_device(kernel_name: &str) -> Result<File> {
    open(kernel_name, "rw", libc::O_EXCL | libc::O_CLOEXEC)
}

/// Opens the whole drive for reading only, e.g. to save it as an image.
pub fn open_device_read_only(kernel_name: &str) -> Result<File> {
    open(kernel_name, "r", libc::O_CLOEXEC)
}

fn open(kernel_name: &str, mode: &str, flags: i32) -> Result<File> {
    let connection = connect()?;
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("flags", Value::from(flags));
    let reply = connection
        .call_method(Some(SERVICE), object_path(kernel_name)?, Some(BLOCK_INTERFACE), "OpenDevice", &(mode, options))
        .map_err(|e| udisks_error(&format!("open /dev/{kernel_name}"), e))?;
    let fd: zvariant::OwnedFd = reply
        .body()
        .deserialize()
        .map_err(|e| Error::Io(std::io::Error::other(format!("unexpected reply from udisks2: {e}"))))?;
    Ok(File::from(OwnedFd::from(fd)))
}

/// Whether udisks2 is reachable at all (not the case in minimal systems or containers).
pub fn available() -> bool {
    connect().is_ok_and(|connection| {
        connection
            .call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "NameHasOwner", &(SERVICE,))
            .ok()
            .and_then(|reply| reply.body().deserialize::<bool>().ok())
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_kernel_names_like_udisks() {
        assert_eq!(object_path("sde1").unwrap().as_str(), "/org/freedesktop/UDisks2/block_devices/sde1");
        assert_eq!(object_path("dm-0").unwrap().as_str(), "/org/freedesktop/UDisks2/block_devices/dm_2d0");
    }
}
