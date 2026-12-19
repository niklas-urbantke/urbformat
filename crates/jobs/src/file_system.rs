// SPDX-License-Identifier: GPL-3.0-or-later
//! File systems urbformat writes onto a stick, shared by ISO mode and
//! formatting.

use urbformat_core::filesystem::fat_label;
use urbformat_core::partition::PartitionType;

/// NTFS allows 32 characters in the volume label.
const NTFS_MAX_LABEL: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileSystem {
    Fat32,
    Ntfs,
}

impl FileSystem {
    /// The label as the file system stores it: FAT32 in upper case with
    /// at most 11 characters, NTFS keeps case and umlauts.
    pub fn label(self, wanted: &str) -> String {
        match self {
            FileSystem::Fat32 => fat_label(wanted),
            FileSystem::Ntfs => wanted.chars().take(NTFS_MAX_LABEL).collect(),
        }
    }

    pub(crate) fn partition_type(self) -> PartitionType {
        match self {
            FileSystem::Fat32 => PartitionType::Fat32,
            FileSystem::Ntfs => PartitionType::Ntfs,
        }
    }
}

impl std::fmt::Display for FileSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            FileSystem::Fat32 => "FAT32",
            FileSystem::Ntfs => "NTFS",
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
    }
}
