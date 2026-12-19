// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads the property lists that `diskutil list -plist` and
//! `diskutil info -plist` print.

use std::collections::HashMap;
use std::path::PathBuf;

use plist::{Dictionary, Value};

use crate::Bus;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskInfo {
    pub identifier: String,
    pub name: String,
    pub size: u64,
    pub block_size: u32,
    pub removable: bool,
    pub internal: bool,
    pub bus: Bus,
    /// APFS container that macOS synthesizes from partitions of other disks.
    /// Not a drive of its own and never a write target.
    pub synthesized: bool,
}

fn dictionary(xml: &[u8]) -> Option<Dictionary> {
    Value::from_reader(std::io::Cursor::new(xml)).ok()?.into_dictionary()
}

fn text(dict: &Dictionary, key: &str) -> Option<String> {
    dict.get(key)?.as_string().map(str::to_string)
}

fn number(dict: &Dictionary, key: &str) -> Option<u64> {
    dict.get(key)?.as_unsigned_integer()
}

fn flag(dict: &Dictionary, key: &str) -> bool {
    dict.get(key).and_then(Value::as_boolean).unwrap_or(false)
}

/// `disk4s1` belongs to the whole disk `disk4`.
pub fn whole_disk(identifier: &str) -> String {
    let digits_end = identifier
        .char_indices()
        .skip(4)
        .find(|(_, c)| !c.is_ascii_digit())
        .map_or(identifier.len(), |(index, _)| index);
    identifier[..digits_end].to_string()
}

/// Answer of `diskutil info -plist diskN`.
pub fn disk_info(xml: &[u8]) -> Option<DiskInfo> {
    let dict = dictionary(xml)?;
    let bus = match text(&dict, "BusProtocol").as_deref() {
        Some("USB") => Bus::Usb,
        Some("Secure Digital") => Bus::Mmc,
        Some("SATA") => Bus::Sata,
        Some("PCI-Express") | Some("NVMe") | Some("Apple Fabric") => Bus::Nvme,
        _ => Bus::Other,
    };
    Some(DiskInfo {
        identifier: text(&dict, "DeviceIdentifier")?,
        name: text(&dict, "MediaName").or_else(|| text(&dict, "IORegistryEntryName")).unwrap_or_default(),
        size: number(&dict, "TotalSize").or_else(|| number(&dict, "Size"))?,
        block_size: number(&dict, "DeviceBlockSize").unwrap_or(512) as u32,
        // Externe Festplatten sind "Ejectable", aber nicht "Removable": sie
        // brauchen wie unter Linux und Windows eine ausdrückliche Freigabe.
        removable: flag(&dict, "Removable") || flag(&dict, "RemovableMedia"),
        internal: flag(&dict, "Internal"),
        bus,
        synthesized: dict.contains_key("APFSPhysicalStores"),
    })
}

/// Whole disks and the mount points on each of them, from `diskutil list -plist`.
pub fn disk_list(xml: &[u8]) -> (Vec<String>, HashMap<String, Vec<PathBuf>>) {
    let Some(dict) = dictionary(xml) else { return (Vec::new(), HashMap::new()) };
    let disks: Vec<String> = dict
        .get("WholeDisks")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|v| v.as_string().map(str::to_string)).collect())
        .unwrap_or_default();
    let mut mounts: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let entries = dict.get("AllDisksAndPartitions").and_then(Value::as_array).cloned().unwrap_or_default();
    for entry in entries.iter().filter_map(Value::as_dictionary) {
        let Some(disk) = text(entry, "DeviceIdentifier") else { continue };
        let mut paths: Vec<PathBuf> = text(entry, "MountPoint").map(PathBuf::from).into_iter().collect();
        for key in ["Partitions", "APFSVolumes"] {
            for part in entry.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_dictionary) {
                paths.extend(text(part, "MountPoint").map(PathBuf::from));
            }
        }
        mounts.entry(disk).or_default().extend(paths);
    }
    (disks, mounts)
}

/// Whole disks behind the boot volume, from `diskutil info -plist /`. With
/// APFS the boot volume sits in a synthesized container; the real disk is
/// listed as its physical store.
pub fn system_disks(xml: &[u8]) -> Vec<String> {
    let Some(dict) = dictionary(xml) else { return Vec::new() };
    let mut disks: Vec<String> = text(&dict, "ParentWholeDisk").into_iter().collect();
    for store in dict.get("APFSPhysicalStores").and_then(Value::as_array).into_iter().flatten() {
        if let Some(name) = store.as_dictionary().and_then(|d| text(d, "APFSPhysicalStore")) {
            disks.push(whole_disk(&name));
        }
    }
    disks
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>BusProtocol</key><string>USB</string>
<key>DeviceBlockSize</key><integer>512</integer>
<key>DeviceIdentifier</key><string>disk4</string>
<key>Internal</key><false/>
<key>MediaName</key><string>Intenso Jet Line</string>
<key>Removable</key><false/>
<key>RemovableMedia</key><true/>
<key>TotalSize</key><integer>62914560000</integer>
</dict></plist>"#;

    const LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>AllDisksAndPartitions</key><array>
<dict><key>DeviceIdentifier</key><string>disk4</string>
<key>Partitions</key><array>
<dict><key>DeviceIdentifier</key><string>disk4s1</string><key>MountPoint</key><string>/Volumes/STICK</string></dict>
</array></dict>
</array>
<key>WholeDisks</key><array><string>disk0</string><string>disk4</string></array>
</dict></plist>"#;

    const ROOT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>APFSPhysicalStores</key><array><dict><key>APFSPhysicalStore</key><string>disk0s2</string></dict></array>
<key>ParentWholeDisk</key><string>disk3</string>
</dict></plist>"#;

    #[test]
    fn reads_disk_info() {
        let info = disk_info(INFO.as_bytes()).unwrap();
        assert_eq!(info.identifier, "disk4");
        assert_eq!(info.name, "Intenso Jet Line");
        assert_eq!(info.size, 62_914_560_000);
        assert!(info.removable && !info.internal && !info.synthesized);
        assert_eq!(info.bus, Bus::Usb);
    }

    #[test]
    fn reads_disk_list_and_mounts() {
        let (disks, mounts) = disk_list(LIST.as_bytes());
        assert_eq!(disks, ["disk0", "disk4"]);
        assert_eq!(mounts["disk4"], [PathBuf::from("/Volumes/STICK")]);
    }

    #[test]
    fn finds_physical_store_of_boot_volume() {
        assert_eq!(system_disks(ROOT.as_bytes()), ["disk3", "disk0"]);
        assert_eq!(whole_disk("disk12s3"), "disk12");
        assert_eq!(whole_disk("disk2"), "disk2");
    }
}
