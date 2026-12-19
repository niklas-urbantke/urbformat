// SPDX-License-Identifier: GPL-3.0-or-later
//! Detects what kind of image a file contains by looking at its first bytes
//! (and, for VHD, at the footer at its end).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::Serialize;

use crate::Result;
use crate::virtual_disk::{self, VirtualDiskFormat, VirtualDiskReader};

const SECTOR: usize = 512;
const ISO_SECTOR: usize = 2048;
/// ISO 9660 volume descriptors start at sector 16.
const ISO_DESCRIPTORS: usize = 16 * ISO_SECTOR;
/// Enough to cover the primary volume descriptor and the El Torito boot record.
pub const HEADER_SIZE: usize = ISO_DESCRIPTORS + 2 * ISO_SECTOR;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Compression {
    Gzip,
    Xz,
    Bzip2,
    Zstd,
    Zip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PartitionTable {
    Mbr,
    Gpt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IsoInfo {
    pub volume_label: String,
    /// Has an El Torito boot record, i.e. boots from optical media.
    pub bootable: bool,
    /// Also carries a partition table, so it can be written 1:1 to a drive (ISOHybrid).
    pub hybrid: Option<PartitionTable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ImageKind {
    Iso(IsoInfo),
    Disk { partition_table: PartitionTable },
    Compressed(Compression),
    /// VHD or VHDX; `size` is the size of the disk inside.
    VirtualDisk { format: VirtualDiskFormat, size: u64, partition_table: Option<PartitionTable> },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageInfo {
    pub size: u64,
    pub kind: ImageKind,
}

impl ImageInfo {
    /// Whether writing the image 1:1 (DD mode) is expected to give a bootable drive.
    pub fn suits_dd_mode(&self) -> bool {
        match &self.kind {
            ImageKind::Iso(iso) => iso.hybrid.is_some(),
            ImageKind::Disk { .. } | ImageKind::Compressed(_) | ImageKind::VirtualDisk { .. } => true,
            ImageKind::Unknown => false,
        }
    }
}

/// Reads the header of `path` and detects the image kind.
pub fn inspect(path: &Path) -> Result<ImageInfo> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    if let Some(map) = virtual_disk::probe(&mut file)? {
        let (format, disk_size) = (map.format, map.size);
        let mut header = Vec::with_capacity(HEADER_SIZE);
        VirtualDiskReader::new(file, map).take(HEADER_SIZE as u64).read_to_end(&mut header)?;
        let partition_table = detect_partition_table(&header);
        return Ok(ImageInfo { size, kind: ImageKind::VirtualDisk { format, size: disk_size, partition_table } });
    }
    let mut header = Vec::with_capacity(HEADER_SIZE);
    file.by_ref().take(HEADER_SIZE as u64).read_to_end(&mut header)?;
    Ok(ImageInfo { size, kind: detect(&header) })
}

/// Detects the image kind from the first bytes of a file (up to `HEADER_SIZE`).
pub fn detect(header: &[u8]) -> ImageKind {
    if let Some(compression) = detect_compression(header) {
        return ImageKind::Compressed(compression);
    }
    let partition_table = detect_partition_table(header);
    if let Some(iso) = detect_iso(header, partition_table) {
        return ImageKind::Iso(iso);
    }
    match partition_table {
        Some(partition_table) => ImageKind::Disk { partition_table },
        None => ImageKind::Unknown,
    }
}

fn detect_compression(header: &[u8]) -> Option<Compression> {
    const MAGICS: [(&[u8], Compression); 5] = [
        (&[0x1f, 0x8b], Compression::Gzip),
        (&[0xfd, b'7', b'z', b'X', b'Z', 0x00], Compression::Xz),
        (b"BZh", Compression::Bzip2),
        (&[0x28, 0xb5, 0x2f, 0xfd], Compression::Zstd),
        (&[b'P', b'K', 0x03, 0x04], Compression::Zip),
    ];
    MAGICS
        .iter()
        .find(|(magic, _)| header.starts_with(magic))
        .map(|(_, compression)| *compression)
}

fn detect_partition_table(header: &[u8]) -> Option<PartitionTable> {
    if header.len() < 2 * SECTOR || header[510..512] != [0x55, 0xaa] {
        return None;
    }
    if &header[SECTOR..SECTOR + 8] == b"EFI PART" {
        return Some(PartitionTable::Gpt);
    }
    // Eine MBR-Signatur allein reicht nicht, auch Bootsektoren von Disketten
    // tragen sie. Erst ein belegter Partitionseintrag macht daraus eine Tabelle.
    let has_partition = (0..4).any(|i| header[446 + i * 16 + 4] != 0);
    has_partition.then_some(PartitionTable::Mbr)
}

fn detect_iso(header: &[u8], partition_table: Option<PartitionTable>) -> Option<IsoInfo> {
    let primary = header.get(ISO_DESCRIPTORS..ISO_DESCRIPTORS + ISO_SECTOR)?;
    if primary[0] != 1 || &primary[1..6] != b"CD001" {
        return None;
    }
    let volume_label = String::from_utf8_lossy(&primary[40..72]).trim().to_string();
    let bootable = header
        .get(ISO_DESCRIPTORS + ISO_SECTOR..HEADER_SIZE)
        .is_some_and(|boot| boot[0] == 0 && &boot[1..6] == b"CD001" && boot[7..].starts_with(b"EL TORITO SPECIFICATION"));
    Some(IsoInfo { volume_label, bootable, hybrid: partition_table })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds a minimal ISO header with optional El Torito record and MBR.
    pub(crate) fn iso_header(label: &str, el_torito: bool, mbr: bool) -> Vec<u8> {
        let mut data = vec![0u8; HEADER_SIZE];
        let primary = &mut data[ISO_DESCRIPTORS..];
        primary[0] = 1;
        primary[1..6].copy_from_slice(b"CD001");
        primary[40..72].fill(b' ');
        primary[40..40 + label.len()].copy_from_slice(label.as_bytes());
        if el_torito {
            let boot = &mut data[ISO_DESCRIPTORS + ISO_SECTOR..];
            boot[1..6].copy_from_slice(b"CD001");
            boot[7..30].copy_from_slice(b"EL TORITO SPECIFICATION");
        }
        if mbr {
            data[446 + 4] = 0x17;
            data[510] = 0x55;
            data[511] = 0xaa;
        }
        data
    }

    #[test]
    fn detects_hybrid_bootable_iso() {
        let kind = detect(&iso_header("UBUNTU 24.04", true, true));
        assert_eq!(
            kind,
            ImageKind::Iso(IsoInfo {
                volume_label: "UBUNTU 24.04".into(),
                bootable: true,
                hybrid: Some(PartitionTable::Mbr),
            })
        );
    }

    #[test]
    fn plain_iso_does_not_suit_dd_mode() {
        let info = ImageInfo { size: 0, kind: detect(&iso_header("WIN11", true, false)) };
        assert!(!info.suits_dd_mode());
    }

    #[test]
    fn detects_gpt_disk_image() {
        let mut data = vec![0u8; 4096];
        data[510] = 0x55;
        data[511] = 0xaa;
        data[512..520].copy_from_slice(b"EFI PART");
        assert_eq!(detect(&data), ImageKind::Disk { partition_table: PartitionTable::Gpt });
    }

    #[test]
    fn boot_signature_without_partitions_is_unknown() {
        let mut data = vec![0u8; 4096];
        data[510] = 0x55;
        data[511] = 0xaa;
        assert_eq!(detect(&data), ImageKind::Unknown);
    }

    #[test]
    fn detects_compression_formats() {
        assert_eq!(detect(&[0x1f, 0x8b, 8, 0]), ImageKind::Compressed(Compression::Gzip));
        assert_eq!(detect(&[0xfd, b'7', b'z', b'X', b'Z', 0]), ImageKind::Compressed(Compression::Xz));
        assert_eq!(detect(b"BZh91AY"), ImageKind::Compressed(Compression::Bzip2));
        assert_eq!(detect(&[0x28, 0xb5, 0x2f, 0xfd, 0]), ImageKind::Compressed(Compression::Zstd));
    }

    #[test]
    fn short_files_are_unknown() {
        assert_eq!(detect(&[1, 2, 3]), ImageKind::Unknown);
    }
}
