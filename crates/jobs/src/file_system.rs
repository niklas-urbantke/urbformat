// SPDX-License-Identifier: GPL-3.0-or-later
//! File systems urbformat writes onto a stick, shared by ISO mode and
//! formatting.

use urbformat_core::filesystem::{ExtVersion, exfat_label, ext_label, fat_label};
use urbformat_core::partition::PartitionType;

/// NTFS allows 32 characters in the volume label.
const NTFS_MAX_LABEL: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileSystem {
    Fat32,
    Ntfs,
    Exfat,
    /// ext2 to ext4 only for formatting, ISO mode copies onto FAT32, NTFS or exFAT.
    Ext2,
    Ext3,
    Ext4,
}

impl FileSystem {
    /// The label as the file system stores it: FAT32 in upper case with
    /// at most 11 characters, NTFS (32) and exFAT (11) keep case and umlauts.
    pub fn label(self, wanted: &str) -> String {
        match self {
            FileSystem::Fat32 => fat_label(wanted),
            FileSystem::Ntfs => wanted.chars().take(NTFS_MAX_LABEL).collect(),
            FileSystem::Exfat => exfat_label(wanted),
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => ext_label(wanted),
        }
    }

    /// The ext variant, `None` for the other file systems.
    pub(crate) fn ext_version(self) -> Option<ExtVersion> {
        match self {
            FileSystem::Ext2 => Some(ExtVersion::Ext2),
            FileSystem::Ext3 => Some(ExtVersion::Ext3),
            FileSystem::Ext4 => Some(ExtVersion::Ext4),
            _ => None,
        }
    }

    pub(crate) fn partition_type(self) -> PartitionType {
        match self {
            FileSystem::Fat32 => PartitionType::Fat32,
            // exFAT teilt sich die Typkennung mit NTFS.
            FileSystem::Ntfs | FileSystem::Exfat => PartitionType::Ntfs,
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => PartitionType::Linux,
        }
    }
}

impl std::fmt::Display for FileSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            FileSystem::Fat32 => "FAT32",
            FileSystem::Ntfs => "NTFS",
            FileSystem::Exfat => "exFAT",
            FileSystem::Ext2 => "ext2",
            FileSystem::Ext3 => "ext3",
            FileSystem::Ext4 => "ext4",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_the_file_system_rules() {
        assert_eq!(FileSystem::Fat32.label("Meine Daten 2026"), "MEINE DATEN");
        assert_eq!(FileSystem::Ntfs.label("Meine Daten 2026"), "Meine Daten 2026");
        assert_eq!(FileSystem::Ntfs.label(&"x".repeat(40)).len(), 32);
        assert_eq!(FileSystem::Exfat.label("Meine Daten 2026"), "Meine Daten");
        assert_eq!(FileSystem::Ext4.label("Meine Daten 2026 äöü"), "Meine Daten 2026");
    }
}
