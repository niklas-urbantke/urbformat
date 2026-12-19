// SPDX-License-Identifier: GPL-3.0-or-later
//! VHDX after Microsoft's specification [MS-VHDX] (version 1.0): a file
//! identifier, two headers, two region tables pointing to the block
//! allocation table (BAT) and the metadata, a log, and the payload blocks.
//! All integers are little-endian, GUIDs in the Windows byte order.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use super::{BlockMap, VirtualDiskFormat};
use crate::{Error, Result, crc32c};

pub const SIGNATURE: &[u8; 8] = b"vhdxfile";
pub(super) const KIB64: u64 = 64 * 1024;
pub(super) const MIB: u64 = 1024 * 1024;
pub(super) const HEADER_OFFSETS: [u64; 2] = [KIB64, 2 * KIB64];
pub(super) const HEADER_SIZE: usize = 4096;
pub(super) const REGION_TABLE_OFFSETS: [u64; 2] = [3 * KIB64, 4 * KIB64];
pub(super) const REGION_TABLE_SIZE: usize = KIB64 as usize;
pub(super) const METADATA_TABLE_SIZE: usize = KIB64 as usize;

/// GUID in the byte order of Windows: the first three fields little-endian.
pub(super) const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> [u8; 16] {
    let a = data1.to_le_bytes();
    let b = data2.to_le_bytes();
    let c = data3.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], data4[0], data4[1], data4[2], data4[3], data4[4], data4[5], data4[6], data4[7]]
}

pub(super) const BAT_REGION: [u8; 16] = guid(0x2dc2_7766, 0xf623, 0x4200, [0x9d, 0x64, 0x11, 0x5e, 0x9b, 0xfd, 0x4a, 0x08]);
pub(super) const METADATA_REGION: [u8; 16] = guid(0x8b7c_a206, 0x4790, 0x4b9a, [0xb8, 0xfe, 0x57, 0x5f, 0x05, 0x0f, 0x88, 0x6e]);
pub(super) const FILE_PARAMETERS: [u8; 16] = guid(0xcaa1_6737, 0xfa36, 0x4d43, [0xb3, 0xb6, 0x33, 0xf0, 0xaa, 0x44, 0xe7, 0x6b]);
pub(super) const VIRTUAL_DISK_SIZE: [u8; 16] = guid(0x2fa5_4224, 0xcd1b, 0x4876, [0xb2, 0x11, 0x5d, 0xbe, 0xd8, 0x3b, 0xf4, 0xb8]);
pub(super) const VIRTUAL_DISK_ID: [u8; 16] = guid(0xbeca_12ab, 0xb2e6, 0x4523, [0x93, 0xef, 0xc3, 0x09, 0xe0, 0x00, 0xc7, 0x46]);
pub(super) const LOGICAL_SECTOR_SIZE: [u8; 16] = guid(0x8141_bf1d, 0xa96f, 0x4709, [0xba, 0x47, 0xf2, 0x33, 0xa8, 0xfa, 0xab, 0x5f]);
pub(super) const PHYSICAL_SECTOR_SIZE: [u8; 16] = guid(0xcda3_48c7, 0x445d, 0x4471, [0x9c, 0xc9, 0xe9, 0x88, 0x52, 0x51, 0xc5, 0x56]);

/// Block states in the low three bits of a BAT entry.
pub(super) const PAYLOAD_BLOCK_ZERO: u64 = 2;
pub(super) const PAYLOAD_BLOCK_FULLY_PRESENT: u64 = 6;
const PAYLOAD_BLOCK_PARTIALLY_PRESENT: u64 = 7;
const HAS_PARENT: u32 = 2;
const IS_REQUIRED: u32 = 4;

/// Sector bitmap blocks interleave the BAT: one after every `chunk ratio`
/// payload entries, each covering 2^23 sectors.
pub(super) fn chunk_ratio(logical_sector_size: u64, block_size: u64) -> u64 {
    (1u64 << 23) * logical_sector_size / block_size
}

/// Index of the BAT entry for a payload block.
pub(super) fn bat_index(block: u64, chunk_ratio: u64) -> u64 {
    block + block / chunk_ratio
}

/// Number of BAT entries of a disk without parent.
pub(super) fn bat_entries(size: u64, block_size: u64, chunk_ratio: u64) -> u64 {
    let payload = size.div_ceil(block_size);
    if payload == 0 { 0 } else { payload + (payload - 1) / chunk_ratio }
}

/// Fills in the CRC-32C, computed with the checksum field (bytes 4 to 7) zeroed.
pub(super) fn seal(structure: &mut [u8]) {
    structure[4..8].fill(0);
    let crc = crc32c::checksum(structure);
    structure[4..8].copy_from_slice(&crc.to_le_bytes());
}

fn valid(structure: &[u8], signature: &[u8; 4]) -> bool {
    if &structure[..4] != signature {
        return false;
    }
    let mut copy = structure.to_vec();
    let stored = le32(&copy, 4);
    copy[4..8].fill(0);
    crc32c::checksum(&copy) == stored
}

fn le16(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(data[at..at + 2].try_into().expect("2 bytes"))
}

fn le32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().expect("4 bytes"))
}

fn le64(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().expect("8 bytes"))
}

fn read_at(file: &mut File, offset: u64, length: usize) -> Result<Vec<u8>> {
    let mut data = vec![0u8; length];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut data)?;
    Ok(data)
}

fn broken(what: &str) -> Error {
    Error::Unsupported(format!("the VHDX is damaged: {what}"))
}

pub(super) fn parse(file: &mut File) -> Result<BlockMap> {
    // Der gültige Kopf mit der höheren Folgenummer gilt.
    let mut current: Option<Vec<u8>> = None;
    for offset in HEADER_OFFSETS {
        let header = read_at(file, offset, HEADER_SIZE)?;
        if valid(&header, b"head") && current.as_ref().is_none_or(|best| le64(&header, 8) > le64(best, 8)) {
            current = Some(header);
        }
    }
    let header = current.ok_or_else(|| broken("no valid header"))?;
    if header[48..64].iter().any(|&b| b != 0) {
        // Ein nicht leeres Protokoll müsste erst eingespielt werden, sonst fehlen Schreibvorgänge.
        return Err(Error::Unsupported(
            "the VHDX has unfinished writes in its log, attach it once in Windows or Hyper-V to complete them".into(),
        ));
    }

    let table = REGION_TABLE_OFFSETS
        .iter()
        .map(|&offset| read_at(file, offset, REGION_TABLE_SIZE))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .find(|table| valid(table, b"regi"))
        .ok_or_else(|| broken("no valid region table"))?;
    let (mut bat, mut metadata) = (None, None);
    for entry in table[16..].chunks_exact(32).take(le32(&table, 8) as usize) {
        let region = (le64(entry, 16), u64::from(le32(entry, 24)));
        match entry[..16].try_into().expect("16 bytes") {
            BAT_REGION => bat = Some(region),
            METADATA_REGION => metadata = Some(region),
            _ if le32(entry, 28) & 1 != 0 => return Err(Error::Unsupported("the VHDX needs a region urbformat does not know".into())),
            _ => {}
        }
    }
    let (bat, metadata) = (bat.ok_or_else(|| broken("no BAT"))?, metadata.ok_or_else(|| broken("no metadata"))?);

    let items = read_at(file, metadata.0, METADATA_TABLE_SIZE)?;
    if &items[..8] != b"metadata" {
        return Err(broken("no metadata table"));
    }
    let (mut block_size, mut size, mut sector_size, mut flags, mut unknown_required) = (None, None, None, 0, false);
    for entry in items[32..].chunks_exact(32).take(usize::from(le16(&items, 10))) {
        let mut value = |length: usize| read_at(file, metadata.0 + u64::from(le32(entry, 16)), length);
        match entry[..16].try_into().expect("16 bytes") {
            FILE_PARAMETERS => {
                let data = value(8)?;
                block_size = Some(u64::from(le32(&data, 0)));
                flags = le32(&data, 4);
            }
            VIRTUAL_DISK_SIZE => size = Some(le64(&value(8)?, 0)),
            LOGICAL_SECTOR_SIZE => sector_size = Some(u64::from(le32(&value(4)?, 0))),
            VIRTUAL_DISK_ID | PHYSICAL_SECTOR_SIZE => {}
            _ => unknown_required |= le32(entry, 24) & IS_REQUIRED != 0,
        }
    }
    // Differenzierende Platten haben zusätzlich den Verweis auf die Elternplatte als Pflichteintrag.
    if flags & HAS_PARENT != 0 {
        return Err(Error::Unsupported("the VHDX is a differencing disk and needs its parent disk".into()));
    }
    if unknown_required {
        return Err(Error::Unsupported("the VHDX needs metadata urbformat does not know".into()));
    }
    let (Some(block_size), Some(size), Some(sector_size)) = (block_size, size, sector_size) else {
        return Err(broken("block size, disk size or sector size missing"));
    };
    if !block_size.is_power_of_two() || !(MIB..=256 * MIB).contains(&block_size) || !matches!(sector_size, 512 | 4096) {
        return Err(broken("invalid block or sector size"));
    }

    let ratio = chunk_ratio(sector_size, block_size);
    let entries = bat_entries(size, block_size, ratio);
    if entries * 8 > bat.1 {
        return Err(broken("the BAT is too small for the disk"));
    }
    let raw = read_at(file, bat.0, entries as usize * 8)?;
    let blocks = (0..size.div_ceil(block_size))
        .map(|block| {
            let entry = le64(&raw, bat_index(block, ratio) as usize * 8);
            match entry & 7 {
                PAYLOAD_BLOCK_FULLY_PRESENT | PAYLOAD_BLOCK_PARTIALLY_PRESENT => Some((entry >> 20) << 20),
                _ => None,
            }
        })
        .collect();
    Ok(BlockMap { format: VirtualDiskFormat::Vhdx, size, block_size, blocks })
}
