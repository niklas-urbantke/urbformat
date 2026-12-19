// SPDX-License-Identifier: GPL-3.0-or-later
//! Layout of a FAT32 volume and its boot sector (Microsoft FAT specification,
//! "FAT: General Overview of On-Disk Format", version 1.03).

use crate::{Error, Result};

pub const FAT_COUNT: u32 = 2;
pub const ROOT_CLUSTER: u32 = 2;
const MIN_RESERVED: u32 = 32;
/// FAT32 needs at least this many clusters, otherwise it would be FAT16.
const MIN_CLUSTERS: u32 = 65_525;
/// Keeps the in-memory FAT below 64 MiB.
const MAX_CLUSTERS: u32 = 16 * 1024 * 1024;
const MAX_CLUSTER_BYTES: u32 = 64 * 1024;
const MEDIA_FIXED: u8 = 0xf8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub reserved_sectors: u32,
    pub fat_sectors: u32,
    pub total_sectors: u32,
    pub clusters: u32,
}

impl Geometry {
    /// Cluster sizes as Windows chooses them, larger only where the cluster
    /// count would get too high.
    pub fn compute(size: u64, bytes_per_sector: u32) -> Result<Self> {
        let total_sectors = u32::try_from(size / u64::from(bytes_per_sector))
            .map_err(|_| Error::Unsupported("the partition is too large for FAT32".into()))?;
        const MIB: u64 = 1024 * 1024;
        let mut cluster_bytes: u32 = match size {
            s if s <= 260 * MIB => 512,
            s if s <= 8 * 1024 * MIB => 4096,
            s if s <= 16 * 1024 * MIB => 8192,
            s if s <= 32 * 1024 * MIB => 16384,
            _ => 32768,
        };
        cluster_bytes = cluster_bytes.max(bytes_per_sector);
        loop {
            let geometry = Self::with_cluster(total_sectors, bytes_per_sector, cluster_bytes / bytes_per_sector);
            match geometry {
                Some(g) if g.clusters > MAX_CLUSTERS && cluster_bytes < MAX_CLUSTER_BYTES => cluster_bytes *= 2,
                Some(g) if g.clusters > MAX_CLUSTERS => {
                    return Err(Error::Unsupported("the partition is too large for FAT32".into()));
                }
                Some(g) if g.clusters >= MIN_CLUSTERS => return Ok(g),
                _ if cluster_bytes > bytes_per_sector => cluster_bytes /= 2,
                _ => {
                    return Err(Error::Unsupported("the partition is too small for FAT32 (at least 33 MB)".into()));
                }
            }
        }
    }

    fn with_cluster(total_sectors: u32, bytes_per_sector: u32, sectors_per_cluster: u32) -> Option<Self> {
        let entries_per_sector = bytes_per_sector / 4;
        let mut reserved = MIN_RESERVED;
        let mut fat_sectors = 0;
        // FAT-Größe und Clusterzahl hängen voneinander ab: wenige Runden genügen.
        for _ in 0..8 {
            let data = total_sectors.checked_sub(reserved + FAT_COUNT * fat_sectors)?;
            let clusters = data / sectors_per_cluster;
            let needed = (clusters + 2).div_ceil(entries_per_sector);
            if needed <= fat_sectors {
                break;
            }
            fat_sectors = needed;
            // Datenbereich auf eine Clustergrenze legen, das hilft Flash-Speicher.
            let metadata = MIN_RESERVED + FAT_COUNT * fat_sectors;
            reserved = MIN_RESERVED + (sectors_per_cluster - metadata % sectors_per_cluster) % sectors_per_cluster;
        }
        let data = total_sectors.checked_sub(reserved + FAT_COUNT * fat_sectors)?;
        let clusters = data / sectors_per_cluster;
        Some(Self { bytes_per_sector, sectors_per_cluster, reserved_sectors: reserved, fat_sectors, total_sectors, clusters })
    }

    pub fn cluster_bytes(&self) -> u64 {
        u64::from(self.bytes_per_sector * self.sectors_per_cluster)
    }

    pub fn fat_offset(&self, copy: u32) -> u64 {
        u64::from(self.reserved_sectors + copy * self.fat_sectors) * u64::from(self.bytes_per_sector)
    }

    /// Byte offset of a cluster inside the partition.
    pub fn cluster_offset(&self, cluster: u32) -> u64 {
        self.fat_offset(FAT_COUNT) + u64::from(cluster - 2) * self.cluster_bytes()
    }

    pub fn boot_sector(&self, volume_id: u32, label: &[u8; 11], hidden_sectors: u32) -> Vec<u8> {
        let mut sector = vec![0u8; self.bytes_per_sector as usize];
        sector[0..3].copy_from_slice(&[0xeb, 0x58, 0x90]);
        sector[3..11].copy_from_slice(b"MSWIN4.1");
        sector[11..13].copy_from_slice(&(self.bytes_per_sector as u16).to_le_bytes());
        sector[13] = self.sectors_per_cluster as u8;
        sector[14..16].copy_from_slice(&(self.reserved_sectors as u16).to_le_bytes());
        sector[16] = FAT_COUNT as u8;
        sector[21] = MEDIA_FIXED;
        sector[24..26].copy_from_slice(&63u16.to_le_bytes());
        sector[26..28].copy_from_slice(&255u16.to_le_bytes());
        sector[28..32].copy_from_slice(&hidden_sectors.to_le_bytes());
        sector[32..36].copy_from_slice(&self.total_sectors.to_le_bytes());
        sector[36..40].copy_from_slice(&self.fat_sectors.to_le_bytes());
        sector[44..48].copy_from_slice(&ROOT_CLUSTER.to_le_bytes());
        sector[48..50].copy_from_slice(&1u16.to_le_bytes());
        sector[50..52].copy_from_slice(&6u16.to_le_bytes());
        sector[64] = 0x80;
        sector[66] = 0x29;
        sector[67..71].copy_from_slice(&volume_id.to_le_bytes());
        sector[71..82].copy_from_slice(label);
        sector[82..90].copy_from_slice(b"FAT32   ");
        let code = crate::bootcode::bios_message(0x5a, crate::bootcode::NOT_BOOTABLE_PARTITION);
        sector[0x5a..0x5a + code.len()].copy_from_slice(&code);
        sector[510] = 0x55;
        sector[511] = 0xaa;
        sector
    }

    pub fn fs_info(&self, free_clusters: u32, next_free: u32) -> Vec<u8> {
        let mut sector = vec![0u8; self.bytes_per_sector as usize];
        sector[0..4].copy_from_slice(&0x4161_5252u32.to_le_bytes());
        sector[484..488].copy_from_slice(&0x6141_7272u32.to_le_bytes());
        sector[488..492].copy_from_slice(&free_clusters.to_le_bytes());
        sector[492..496].copy_from_slice(&next_free.to_le_bytes());
        sector[508..512].copy_from_slice(&0xaa55_0000u32.to_le_bytes());
        sector
    }

    /// First two FAT entries: media byte and the "cleanly unmounted" bits.
    pub fn reserved_fat_entries() -> [u32; 2] {
        [0x0fff_ff00 | u32::from(MEDIA_FIXED), 0x0fff_ffff]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    #[test]
    fn picks_windows_cluster_sizes() {
        assert_eq!(Geometry::compute(64 * MIB, 512).unwrap().cluster_bytes(), 512);
        assert_eq!(Geometry::compute(4096 * MIB, 512).unwrap().cluster_bytes(), 4096);
        assert_eq!(Geometry::compute(62_900 * MIB, 512).unwrap().cluster_bytes(), 32768);
    }

    #[test]
    fn fat_covers_all_clusters_and_data_is_aligned() {
        for size in [40 * MIB, 64 * MIB, 1000 * MIB, 62_900 * MIB] {
            let g = Geometry::compute(size, 512).unwrap();
            assert!(u64::from(g.fat_sectors) * 128 >= u64::from(g.clusters) + 2, "{size}");
            assert!(g.clusters >= MIN_CLUSTERS);
            let data_start = g.reserved_sectors + FAT_COUNT * g.fat_sectors;
            assert_eq!(data_start % g.sectors_per_cluster, 0);
            assert!(u64::from(data_start) + u64::from(g.clusters) * u64::from(g.sectors_per_cluster) <= u64::from(g.total_sectors));
        }
    }

    #[test]
    fn rejects_tiny_partitions() {
        assert!(Geometry::compute(16 * MIB, 512).is_err());
    }
}
