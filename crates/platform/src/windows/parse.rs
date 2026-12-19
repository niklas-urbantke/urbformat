// SPDX-License-Identifier: GPL-3.0-or-later
//! Decodes the answers of Windows drive queries (DeviceIoControl). Kept free
//! of Windows calls, so the tests run on every platform.

use crate::Bus;

// STORAGE_BUS_TYPE aus winioctl.h
const BUS_USB: i32 = 7;
const BUS_SATA: i32 = 11;
const BUS_SD: i32 = 12;
const BUS_MMC: i32 = 13;
const BUS_NVME: i32 = 17;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageDescriptor {
    pub vendor: String,
    pub model: String,
    pub serial: String,
    pub removable: bool,
    pub bus: Bus,
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?))
}

fn i64_at(data: &[u8], offset: usize) -> Option<i64> {
    Some(i64::from_le_bytes(data.get(offset..offset + 8)?.try_into().ok()?))
}

/// Null-terminated ASCII string at `offset`, as used in STORAGE_DEVICE_DESCRIPTOR.
fn string_at(data: &[u8], offset: u32) -> String {
    if offset == 0 {
        return String::new();
    }
    let bytes = data.get(offset as usize..).unwrap_or_default();
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// STORAGE_DEVICE_DESCRIPTOR from IOCTL_STORAGE_QUERY_PROPERTY.
pub fn storage_descriptor(data: &[u8]) -> Option<StorageDescriptor> {
    let bus = match u32_at(data, 28)? as i32 {
        BUS_USB => Bus::Usb,
        BUS_SATA => Bus::Sata,
        BUS_SD | BUS_MMC => Bus::Mmc,
        BUS_NVME => Bus::Nvme,
        _ => Bus::Other,
    };
    Some(StorageDescriptor {
        vendor: string_at(data, u32_at(data, 12)?),
        model: string_at(data, u32_at(data, 16)?),
        serial: string_at(data, u32_at(data, 24)?),
        removable: *data.get(10)? != 0,
        bus,
    })
}

/// Size and sector size from DISK_GEOMETRY_EX (IOCTL_DISK_GET_DRIVE_GEOMETRY_EX).
pub fn geometry(data: &[u8]) -> Option<(u64, u32)> {
    let sector_size = u32_at(data, 20)?;
    let size = u64::try_from(i64_at(data, 24)?).ok()?;
    Some((size, sector_size))
}

/// Disk numbers from VOLUME_DISK_EXTENTS (IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS).
pub fn disk_numbers(data: &[u8]) -> Vec<u32> {
    let count = u32_at(data, 0).unwrap_or(0) as usize;
    // Die Einträge beginnen wegen der 8-Byte-Ausrichtung bei Offset 8 und sind je 24 Byte lang.
    (0..count).filter_map(|index| u32_at(data, 8 + index * 24)).collect()
}

/// Splits a REG_MULTI_SZ style list of UTF-16 strings.
pub fn multi_string(units: &[u16]) -> Vec<String> {
    units
        .split(|&unit| unit == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// Disk number from a path like `\\.\PhysicalDrive3`.
pub fn disk_number(path: &str) -> Option<u32> {
    path.strip_prefix(r"\\.\PhysicalDrive")?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_storage_descriptor() {
        let mut data = vec![0u8; 128];
        data[10] = 1;
        data[12..16].copy_from_slice(&64u32.to_le_bytes());
        data[16..20].copy_from_slice(&72u32.to_le_bytes());
        data[24..28].copy_from_slice(&90u32.to_le_bytes());
        data[28..32].copy_from_slice(&7u32.to_le_bytes());
        data[64..71].copy_from_slice(b"Intenso");
        data[72..89].copy_from_slice(b"Jet Line         ");
        data[90..95].copy_from_slice(b" 1234");
        let descriptor = storage_descriptor(&data).unwrap();
        assert_eq!(descriptor.vendor, "Intenso");
        assert_eq!(descriptor.model, "Jet Line");
        assert_eq!(descriptor.serial, "1234");
        assert!(descriptor.removable);
        assert_eq!(descriptor.bus, Bus::Usb);
    }

    #[test]
    fn decodes_geometry_and_extents() {
        let mut geometry_data = vec![0u8; 32];
        geometry_data[20..24].copy_from_slice(&512u32.to_le_bytes());
        geometry_data[24..32].copy_from_slice(&62_914_560_000i64.to_le_bytes());
        assert_eq!(geometry(&geometry_data), Some((62_914_560_000, 512)));

        let mut extents = vec![0u8; 8 + 2 * 24];
        extents[0..4].copy_from_slice(&2u32.to_le_bytes());
        extents[8..12].copy_from_slice(&1u32.to_le_bytes());
        extents[32..36].copy_from_slice(&4u32.to_le_bytes());
        assert_eq!(disk_numbers(&extents), vec![1, 4]);
    }

    #[test]
    fn splits_paths_and_lists() {
        assert_eq!(disk_number(r"\\.\PhysicalDrive12"), Some(12));
        assert_eq!(disk_number("/dev/sdb"), None);
        let units: Vec<u16> = "C:\\\0D:\\mnt\\\0\0".encode_utf16().collect();
        assert_eq!(multi_string(&units), vec!["C:\\", "D:\\mnt\\"]);
    }
}
