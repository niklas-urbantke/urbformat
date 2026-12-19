// SPDX-License-Identifier: GPL-3.0-or-later
//! Layout of an exFAT volume and its boot region, after the exFAT file
//! system specification published by Microsoft (2019), sections 3 and 4.

use crate::{Error, Result};

/// Main and backup boot region have 12 sectors each.
const BOOT_REGION_SECTORS: u32 = 12;
/// The FAT may start after both boot regions at the earliest.
const MIN_FAT_OFFSET: u32 = 2 * BOOT_REGION_SECTORS;
/// The specification allows at most this many clusters.
const MAX_CLUSTERS: u64 = 0xffff_fff5;
/// Volumes below 1 MiB are not allowed.
const MIN_VOLUME_BYTES: u64 = 1024 * 1024;

/// Placement of FAT and cluster heap, all values in sectors unless named
/// otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub volume_sectors: u64,
    pub fat_offset: u32,
    pub fat_length: u32,
    pub heap_offset: u32,
    pub cluster_count: u32,
}

/// Cluster size as Windows chooses it when formatting.
fn default_cluster_bytes(size: u64) -> u32 {
    const MIB: u64 = 1024 * 1024;
    match size {
        s if s <= 256 * MIB => 4 * 1024,
        s if s <= 32 * 1024 * MIB => 32 * 1024,
        _ => 128 * 1024,
    }
}

impl Geometry {
    pub fn compute(size: u64, bytes_per_sector: u32) -> Result<Self> {
        if !bytes_per_sector.is_power_of_two() || !(512..=4096).contains(&bytes_per_sector) {
            return Err(Error::Unsupported(format!("exFAT does not support {bytes_per_sector}-byte sectors")));
        }
        if size < MIN_VOLUME_BYTES {
            return Err(Error::FileSystem("the partition is too small for exFAT".into()));
        }
        let sectors_per_cluster = (default_cluster_bytes(size) / bytes_per_sector).max(1);
        let volume_sectors = size / u64::from(bytes_per_sector);
        // FAT und Clusterbereich beginnen auf Clustergrenzen, das schont Flash-Speicher.
        let fat_offset = MIN_FAT_OFFSET.next_multiple_of(sectors_per_cluster);
        let spc = u64::from(sectors_per_cluster);
        let upper_bound = ((volume_sectors - u64::from(fat_offset)) / spc).min(MAX_CLUSTERS);
        let fat_length = ((upper_bound + 2) * 4).div_ceil(u64::from(bytes_per_sector));
        let heap_offset = (u64::from(fat_offset) + fat_length).next_multiple_of(spc);
        if heap_offset + spc * 4 > volume_sectors {
            return Err(Error::FileSystem("the partition is too small for exFAT".into()));
        }
        let cluster_count = ((volume_sectors - heap_offset) / spc).min(MAX_CLUSTERS);
        Ok(Self {
            bytes_per_sector,
            sectors_per_cluster,
            volume_sectors,
            fat_offset,
            fat_length: u32::try_from(fat_length).map_err(|_| Error::FileSystem("FAT too large".into()))?,
            heap_offset: u32::try_from(heap_offset).map_err(|_| Error::Unsupported("the partition is too large for exFAT".into()))?,
            cluster_count: cluster_count as u32,
        })
    }

    pub fn cluster_bytes(&self) -> u64 {
        u64::from(self.sectors_per_cluster) * u64::from(self.bytes_per_sector)
    }

    pub fn cluster_offset(&self, cluster: u32) -> u64 {
        (u64::from(self.heap_offset) + u64::from(cluster - 2) * u64::from(self.sectors_per_cluster)) * u64::from(self.bytes_per_sector)
    }

    pub fn fat_offset_bytes(&self) -> u64 {
        u64::from(self.fat_offset) * u64::from(self.bytes_per_sector)
    }

    pub fn fat_length_bytes(&self) -> u64 {
        u64::from(self.fat_length) * u64::from(self.bytes_per_sector)
    }

    /// The 12 sectors of a boot region: boot sector, eight extended boot
    /// sectors, OEM parameters, a reserved sector and the checksum sector.
    pub fn boot_region(&self, partition_offset: u64, serial: u32, root_cluster: u32, percent_in_use: u8) -> Vec<u8> {
        let sector = self.bytes_per_sector as usize;
        let mut region = vec![0u8; BOOT_REGION_SECTORS as usize * sector];
        let boot = &mut region[..sector];
        boot[..3].copy_from_slice(&[0xeb, 0x76, 0x90]);
        boot[3..11].copy_from_slice(b"EXFAT   ");
        boot[64..72].copy_from_slice(&partition_offset.to_le_bytes());
        boot[72..80].copy_from_slice(&self.volume_sectors.to_le_bytes());
        boot[80..84].copy_from_slice(&self.fat_offset.to_le_bytes());
        boot[84..88].copy_from_slice(&self.fat_length.to_le_bytes());
        boot[88..92].copy_from_slice(&self.heap_offset.to_le_bytes());
        boot[92..96].copy_from_slice(&self.cluster_count.to_le_bytes());
        boot[96..100].copy_from_slice(&root_cluster.to_le_bytes());
        boot[100..104].copy_from_slice(&serial.to_le_bytes());
        boot[104..106].copy_from_slice(&0x0100u16.to_le_bytes());
        boot[108] = self.bytes_per_sector.trailing_zeros() as u8;
        boot[109] = self.sectors_per_cluster.trailing_zeros() as u8;
        boot[110] = 1;
        boot[111] = 0x80;
        boot[112] = percent_in_use;
        // Kein Bootcode: der Bereich hält den Prozessor an, wie bei mkfs.exfat.
        boot[120..510].fill(0xf4);
        boot[510] = 0x55;
        boot[511] = 0xaa;
        for index in 1..=8 {
            region[(index + 1) * sector - 2..(index + 1) * sector].copy_from_slice(&[0x55, 0xaa]);
        }
        let checksum = boot_checksum(&region[..11 * sector]);
        for chunk in region[11 * sector..].chunks_mut(4) {
            chunk.copy_from_slice(&checksum.to_le_bytes());
        }
        region
    }
}

/// Checksum over the first 11 sectors, without the fields that change while
/// the volume is in use (VolumeFlags and PercentInUse).
pub fn boot_checksum(sectors: &[u8]) -> u32 {
    sectors
        .iter()
        .enumerate()
        .filter(|(index, _)| !matches!(index, 106 | 107 | 112))
        .fold(0u32, |sum, (_, byte)| sum.rotate_right(1).wrapping_add(u32::from(*byte)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    #[test]
    fn follows_the_windows_cluster_sizes() {
        assert_eq!(Geometry::compute(64 * MIB, 512).unwrap().cluster_bytes(), 4096);
        assert_eq!(Geometry::compute(16 * 1024 * MIB, 512).unwrap().cluster_bytes(), 32 * 1024);
        let large = Geometry::compute(64 * 1024 * MIB, 512).unwrap();
        assert_eq!(large.cluster_bytes(), 128 * 1024);
        assert_eq!(large.heap_offset % large.sectors_per_cluster, 0);
        assert!(u64::from(large.fat_length) * 512 >= (u64::from(large.cluster_count) + 2) * 4);
        assert!(u64::from(large.heap_offset) + u64::from(large.cluster_count) * 256 <= large.volume_sectors);
    }

    #[test]
    fn boot_region_is_consistent() {
        let geometry = Geometry::compute(64 * MIB, 512).unwrap();
        let region = geometry.boot_region(2048, 0x1234_5678, 4, 0);
        assert_eq!(&region[3..11], b"EXFAT   ");
        assert_eq!(&region[2 * 512 - 4..2 * 512], &[0, 0, 0x55, 0xaa]);
        let checksum = boot_checksum(&region[..11 * 512]);
        assert_eq!(&region[11 * 512..11 * 512 + 4], &checksum.to_le_bytes());
        // PercentInUse zählt nicht zur Prüfsumme.
        assert_eq!(checksum, boot_checksum(&geometry.boot_region(2048, 0x1234_5678, 4, 50)[..11 * 512]));
        assert!(Geometry::compute(512 * 1024, 512).is_err());
        assert!(Geometry::compute(64 * MIB, 520).is_err());
    }
}
