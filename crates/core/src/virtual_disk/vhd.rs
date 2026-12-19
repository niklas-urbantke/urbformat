// SPDX-License-Identifier: GPL-3.0-or-later
//! VHD images after the "Virtual Hard Disk Image Format Specification" that
//! Microsoft published (version 1.0, 2006). urbformat writes fixed VHDs,
//! the raw contents of a drive followed by a 512-byte footer, which Windows
//! mounts directly and Hyper-V, VirtualBox and QEMU start. It reads fixed
//! and dynamic ones.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use super::{BlockMap, VirtualDiskFormat};
use crate::{Error, Result};

/// Largest size the format describes (2040 GB).
pub const MAX_SIZE: u64 = 65_535 * 16 * 255 * 512;
pub const FOOTER_SIZE: usize = 512;
const COOKIE: &[u8; 8] = b"conectix";
const FEATURES_RESERVED: u32 = 0x0000_0002;
const VERSION: u32 = 0x0001_0000;
const FIXED_DATA_OFFSET: u64 = u64::MAX;
const DISK_TYPE_FIXED: u32 = 2;
const DISK_TYPE_DYNAMIC: u32 = 3;
const DISK_TYPE_DIFFERENCING: u32 = 4;
const DYNAMIC_COOKIE: &[u8; 8] = b"cxsparse";
const UNUSED_BLOCK: u32 = u32::MAX;
/// Seconds between 1970-01-01 and 2000-01-01, the epoch of VHD.
const VHD_EPOCH: u64 = 946_684_800;

/// Cylinders, heads and sectors per track, as the specification computes
/// them in its appendix.
fn geometry(size: u64) -> (u16, u8, u8) {
    let total = (size / 512).min(65_535 * 16 * 255);
    let (sectors, heads, cylinder_heads) = if total >= 65_535 * 16 * 63 {
        (255, 16, total / 255)
    } else {
        let mut sectors = 17;
        let mut cylinder_heads = total / sectors;
        let mut heads = cylinder_heads.div_ceil(1024).max(4);
        if cylinder_heads >= heads * 1024 || heads > 16 {
            sectors = 31;
            heads = 16;
            cylinder_heads = total / sectors;
        }
        if cylinder_heads >= heads * 1024 {
            sectors = 63;
            heads = 16;
            cylinder_heads = total / sectors;
        }
        (sectors, heads, cylinder_heads)
    };
    ((cylinder_heads / heads) as u16, heads as u8, sectors as u8)
}

/// Footer of a fixed VHD for `size` bytes of disk contents.
pub fn fixed_footer(size: u64, unix_time: u64, unique_id: [u8; 16]) -> [u8; FOOTER_SIZE] {
    let mut footer = [0u8; FOOTER_SIZE];
    footer[0..8].copy_from_slice(COOKIE);
    footer[8..12].copy_from_slice(&FEATURES_RESERVED.to_be_bytes());
    footer[12..16].copy_from_slice(&VERSION.to_be_bytes());
    footer[16..24].copy_from_slice(&FIXED_DATA_OFFSET.to_be_bytes());
    footer[24..28].copy_from_slice(&(unix_time.saturating_sub(VHD_EPOCH) as u32).to_be_bytes());
    footer[28..32].copy_from_slice(b"urbf");
    footer[32..36].copy_from_slice(&VERSION.to_be_bytes());
    footer[36..40].copy_from_slice(b"Wi2k");
    footer[40..48].copy_from_slice(&size.to_be_bytes());
    footer[48..56].copy_from_slice(&size.to_be_bytes());
    let (cylinders, heads, sectors) = geometry(size);
    footer[56..58].copy_from_slice(&cylinders.to_be_bytes());
    footer[58] = heads;
    footer[59] = sectors;
    footer[60..64].copy_from_slice(&DISK_TYPE_FIXED.to_be_bytes());
    footer[68..84].copy_from_slice(&unique_id);
    // Einerkomplement der Bytesumme ohne das Prüfsummenfeld selbst.
    let sum = footer.iter().fold(0u32, |sum, byte| sum.wrapping_add(u32::from(*byte)));
    footer[64..68].copy_from_slice(&(!sum).to_be_bytes());
    footer
}

fn be32(data: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(data[at..at + 4].try_into().expect("4 bytes"))
}

fn be64(data: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(data[at..at + 8].try_into().expect("8 bytes"))
}

/// Finds the footer: at the end of every VHD, dynamic ones also carry a copy
/// at the start. `Ok(None)` when the file is no VHD.
pub(super) fn parse(file: &mut File, length: u64) -> Result<Option<BlockMap>> {
    if length < FOOTER_SIZE as u64 {
        return Ok(None);
    }
    let mut footer = [0u8; FOOTER_SIZE];
    file.seek(SeekFrom::Start(length - FOOTER_SIZE as u64))?;
    file.read_exact(&mut footer)?;
    if &footer[..8] != COOKIE {
        // Eine dynamische VHD, deren Ende fehlt oder kaputt ist, zeigt die Kopie am Anfang.
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut footer)?;
        if &footer[..8] != COOKIE {
            return Ok(None);
        }
    }
    let size = be64(&footer, 48);
    let broken = |what: &str| Error::Unsupported(format!("the VHD is damaged: {what}"));
    match be32(&footer, 60) {
        DISK_TYPE_FIXED => {
            if size > length - FOOTER_SIZE as u64 {
                return Err(broken("the file is shorter than the disk"));
            }
            Ok(Some(BlockMap { format: VirtualDiskFormat::Vhd, size, block_size: size.max(1), blocks: vec![Some(0)] }))
        }
        DISK_TYPE_DYNAMIC => {
            let mut header = [0u8; 1024];
            file.seek(SeekFrom::Start(be64(&footer, 16)))?;
            file.read_exact(&mut header)?;
            if &header[..8] != DYNAMIC_COOKIE {
                return Err(broken("the dynamic disk header is missing"));
            }
            let table = be64(&header, 16);
            let entries = be32(&header, 28) as u64;
            let block_size = u64::from(be32(&header, 32));
            if block_size == 0 || block_size % 512 != 0 || entries < size.div_ceil(block_size) {
                return Err(broken("the block table does not fit the disk size"));
            }
            let mut raw = vec![0u8; entries as usize * 4];
            file.seek(SeekFrom::Start(table))?;
            file.read_exact(&mut raw)?;
            // Vor jedem Block liegt eine Sektor-Bitmap, auf ganze Sektoren aufgerundet.
            let bitmap = (block_size / 512).div_ceil(8).div_ceil(512) * 512;
            let blocks = raw
                .chunks_exact(4)
                .map(|entry| match be32(entry, 0) {
                    UNUSED_BLOCK => None,
                    sector => Some(u64::from(sector) * 512 + bitmap),
                })
                .collect();
            Ok(Some(BlockMap { format: VirtualDiskFormat::Vhd, size, block_size, blocks }))
        }
        DISK_TYPE_DIFFERENCING => Err(Error::Unsupported("the VHD is a differencing disk and needs its parent disk".into())),
        other => Err(broken(&format!("unknown disk type {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_fields_and_checksum() {
        let footer = fixed_footer(64 << 20, VHD_EPOCH + 10, [7; 16]);
        assert_eq!(&footer[..8], b"conectix");
        assert_eq!(u32::from_be_bytes(footer[24..28].try_into().unwrap()), 10);
        assert_eq!(u64::from_be_bytes(footer[48..56].try_into().unwrap()), 64 << 20);
        let stored = u32::from_be_bytes(footer[64..68].try_into().unwrap());
        let mut zeroed = footer;
        zeroed[64..68].fill(0);
        assert_eq!(stored, !zeroed.iter().fold(0u32, |s, b| s.wrapping_add(u32::from(*b))));
    }

    #[test]
    fn geometry_follows_the_specification() {
        // 64 MiB: 131072 Sektoren, 17 je Spur ergeben 7710 Spuren auf 8 Köpfen.
        assert_eq!(geometry(64 << 20), (963, 8, 17));
        assert_eq!(geometry(MAX_SIZE + 512).1, 16);
        assert_eq!(geometry(MAX_SIZE).2, 255);
    }
}
