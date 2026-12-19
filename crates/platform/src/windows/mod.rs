// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows drive access through DeviceIoControl, as Rufus does it.
//!
//! Physical drives are `\\.\PhysicalDriveN`. Before writing, every volume on
//! the drive is locked and dismounted; the locks are held until writing is
//! done, otherwise Windows mounts the volumes again in between.

pub(crate) mod parse;

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_FUNCTION, ERROR_SHARING_VIOLATION, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_SHARE_READ, FILE_SHARE_WRITE, FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetVolumeNameForVolumeMountPointW,
    GetVolumePathNameW, GetVolumePathNamesForVolumeNameW, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_UPDATE_PROPERTIES,
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, StorageDeviceProperty,
};
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;

use crate::{Device, DriveFile, Error, Result};

const MAX_DRIVES: u32 = 64;
const LOCK_ATTEMPTS: u32 = 20;
const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn from_wide(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

fn ioctl(file: &File, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
    let mut returned = 0u32;
    // SAFETY: Ein- und Ausgabepuffer gehören uns und sind mit ihrer Länge übergeben.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle() as HANDLE,
            code,
            if input.is_empty() { std::ptr::null() } else { input.as_ptr().cast::<c_void>() },
            input.len() as u32,
            if output.is_empty() { std::ptr::null_mut() } else { output.as_mut_ptr().cast::<c_void>() },
            output.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(returned as usize) }
}

/// Opens a drive or volume only to query it, which needs no administrator rights.
fn open_for_query(path: &str) -> io::Result<File> {
    OpenOptions::new().access_mode(0).share_mode(SHARE_ALL).open(path)
}

fn map_open_error(error: io::Error, path: &str) -> Error {
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_ACCESS_DENIED) => Error::PermissionDenied(path.to_string()),
        Some(ERROR_SHARING_VIOLATION) => Error::Busy(path.to_string()),
        _ => Error::Io(error),
    }
}

struct Volume {
    /// `\\?\Volume{...}\`
    name: String,
    disks: Vec<u32>,
    mountpoints: Vec<PathBuf>,
}

impl Volume {
    /// Path to open the volume itself: the name without the final backslash.
    fn device_path(&self) -> &str {
        self.name.trim_end_matches('\\')
    }
}

fn volumes() -> Vec<Volume> {
    let mut buffer = [0u16; 260];
    // SAFETY: Der Puffer ist groß genug für einen Volumenamen (MAX_PATH).
    let handle = unsafe { FindFirstVolumeW(buffer.as_mut_ptr(), buffer.len() as u32) };
    if handle == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut result = Vec::new();
    loop {
        let name = from_wide(&buffer);
        let disks = open_for_query(name.trim_end_matches('\\'))
            .ok()
            .and_then(|file| {
                let mut output = vec![0u8; 8 + 24 * 32];
                ioctl(&file, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &[], &mut output).ok()?;
                Some(parse::disk_numbers(&output))
            })
            .unwrap_or_default();
        let mountpoints = mount_points(&name);
        result.push(Volume { name, disks, mountpoints });
        // SAFETY: handle stammt von FindFirstVolumeW, der Puffer wie oben.
        if unsafe { FindNextVolumeW(handle, buffer.as_mut_ptr(), buffer.len() as u32) } == 0 {
            break;
        }
    }
    // SAFETY: handle ist gültig und wird nur hier geschlossen.
    unsafe { FindVolumeClose(handle) };
    result
}

fn mount_points(volume: &str) -> Vec<PathBuf> {
    let name = wide(volume);
    let mut buffer = vec![0u16; 1024];
    let mut needed = 0u32;
    // SAFETY: name ist nullterminiert, der Puffer mit seiner Länge übergeben.
    let ok = unsafe { GetVolumePathNamesForVolumeNameW(name.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32, &mut needed) };
    if ok == 0 {
        return Vec::new();
    }
    parse::multi_string(&buffer).into_iter().map(PathBuf::from).collect()
}

/// Volume holding the Windows directory, e.g. `\\?\Volume{...}\` for C:.
fn system_volume() -> Option<String> {
    let mut directory = [0u16; 260];
    // SAFETY: Puffer mit Länge übergeben.
    let length = unsafe { GetSystemWindowsDirectoryW(directory.as_mut_ptr(), directory.len() as u32) };
    if length == 0 {
        return None;
    }
    let mut root = [0u16; 260];
    // SAFETY: directory ist nullterminiert, root mit Länge übergeben.
    if unsafe { GetVolumePathNameW(directory.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
        return None;
    }
    let mut volume = [0u16; 260];
    // SAFETY: root ist nullterminiert, volume mit Länge übergeben.
    if unsafe { GetVolumeNameForVolumeMountPointW(root.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) } == 0 {
        return None;
    }
    Some(from_wide(&volume))
}

fn query_drive(number: u32) -> Option<(parse::StorageDescriptor, u64, u32)> {
    let file = open_for_query(&format!(r"\\.\PhysicalDrive{number}")).ok()?;
    let mut query = [0u8; 12];
    query[0..4].copy_from_slice(&StorageDeviceProperty.to_le_bytes());
    query[4..8].copy_from_slice(&PropertyStandardQuery.to_le_bytes());
    let mut descriptor = vec![0u8; 1024];
    ioctl(&file, IOCTL_STORAGE_QUERY_PROPERTY, &query, &mut descriptor).ok()?;
    let mut geometry = vec![0u8; 256];
    ioctl(&file, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], &mut geometry).ok()?;
    let (size, sector_size) = parse::geometry(&geometry)?;
    Some((parse::storage_descriptor(&descriptor)?, size, sector_size))
}

pub fn list_devices() -> Result<Vec<Device>> {
    let volumes = volumes();
    let system = system_volume();
    let system_disks: HashSet<u32> =
        volumes.iter().filter(|v| Some(&v.name) == system.as_ref()).flat_map(|v| v.disks.clone()).collect();
    let mut mounts: HashMap<u32, Vec<PathBuf>> = HashMap::new();
    for volume in &volumes {
        for disk in &volume.disks {
            mounts.entry(*disk).or_default().extend(volume.mountpoints.iter().cloned());
        }
    }

    let mut devices = Vec::new();
    for number in 0..MAX_DRIVES {
        let Some((descriptor, size, sector_size)) = query_drive(number) else { continue };
        devices.push(Device {
            path: PathBuf::from(format!(r"\\.\PhysicalDrive{number}")),
            vendor: descriptor.vendor,
            model: descriptor.model,
            serial: descriptor.serial,
            size,
            sector_size,
            removable: descriptor.removable,
            bus: descriptor.bus,
            mountpoints: mounts.remove(&number).unwrap_or_default(),
            is_system: system_disks.contains(&number),
        });
    }
    Ok(devices)
}

/// Unmounting happens in `open_for_write`, because the volume locks have to
/// stay alive until writing is done.
pub fn unmount(_device: &Device) -> Result<()> {
    Ok(())
}

/// Tells Windows to read the new partition table once writing is done.
struct RefreshOnDrop(File);

impl Drop for RefreshOnDrop {
    fn drop(&mut self) {
        let _ = ioctl(&self.0, IOCTL_DISK_UPDATE_PROPERTIES, &[], &mut []);
    }
}

fn lock_and_dismount(volume: &Volume) -> Result<File> {
    let path = volume.device_path();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(SHARE_ALL)
        .open(path)
        .map_err(|e| map_open_error(e, path))?;
    // Programme wie der Explorer halten Volumes kurz offen: einige Versuche abwarten.
    let mut attempt = 0;
    while let Err(error) = ioctl(&file, FSCTL_LOCK_VOLUME, &[], &mut []) {
        attempt += 1;
        if attempt >= LOCK_ATTEMPTS {
            return Err(Error::Unmount { path: path.to_string(), reason: error.to_string() });
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    ioctl(&file, FSCTL_DISMOUNT_VOLUME, &[], &mut [])
        .map_err(|error| Error::Unmount { path: path.to_string(), reason: error.to_string() })?;
    Ok(file)
}

pub fn open_for_write(device: &Device) -> Result<DriveFile> {
    let path = device.path.display().to_string();
    let number = parse::disk_number(&path).ok_or_else(|| Error::DeviceGone(path.clone()))?;
    let mut guards: Vec<Box<dyn Send>> = Vec::new();
    guards.push(Box::new(RefreshOnDrop(open_for_query(&path).map_err(|e| map_open_error(e, &path))?)));
    for volume in volumes().iter().filter(|v| v.disks.contains(&number)) {
        guards.push(Box::new(lock_and_dismount(volume)?));
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(SHARE_ALL)
        .open(&path)
        .map_err(|e| map_open_error(e, &path))?;
    Ok(DriveFile::with_guards(file, guards))
}

pub fn open_for_read(device: &Device) -> Result<DriveFile> {
    let path = device.path.display().to_string();
    OpenOptions::new()
        .read(true)
        .share_mode(SHARE_ALL)
        .open(&path)
        .map(DriveFile::new)
        .map_err(|e| map_open_error(e, &path))
}

pub fn sync_drive(file: &File) -> Result<()> {
    match file.sync_all() {
        // Physische Laufwerke werden ungepuffert beschrieben, manche Treiber
        // (etwa für VHDs) kennen FlushFileBuffers trotzdem nicht.
        Err(error) if error.raw_os_error() == Some(ERROR_INVALID_FUNCTION as i32) => Ok(()),
        other => other.map_err(Error::Io),
    }
}

/// Physical drives are not cached by Windows, so verifying reads the hardware anyway.
pub fn drop_caches(_file: &File) -> Result<()> {
    Ok(())
}
