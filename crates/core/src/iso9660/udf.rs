// SPDX-License-Identifier: GPL-3.0-or-later
//! UDF reader (ECMA-167 with the OSTA UDF profile), as found on Windows ISOs.
//! Their ISO 9660 part only holds a README.TXT, everything else lives in UDF.
//!
//! Only what ISO images use is supported: one partition, 2048-byte blocks,
//! file entries with short, long or embedded allocation descriptors.

use std::collections::HashSet;
use std::io::{Read, Seek};

use super::{Entry, Extent, SECTOR, read_at};
use crate::{Error, Result};

const ANCHOR_SECTOR: u64 = 256;
/// Volume recognition sequence starts here, after the ISO 9660 descriptors.
const VRS_FIRST: u64 = 16;
const VRS_LAST: u64 = 64;
const MAX_DIRECTORY: u64 = 64 * 1024 * 1024;
/// A single allocation descriptor covers at most 1 GiB minus one block.
const MAX_AD_LENGTH: u32 = 0x3fff_ffff;

const TAG_PARTITION: u16 = 5;
const TAG_LOGICAL_VOLUME: u16 = 6;
const TAG_TERMINATOR: u16 = 8;
const TAG_FILE_SET: u16 = 256;
const TAG_FILE_IDENTIFIER: u16 = 257;
const TAG_FILE_ENTRY: u16 = 261;
const TAG_EXTENDED_FILE_ENTRY: u16 = 266;

fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn u64_at(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap())
}

fn invalid(reason: &str) -> Error {
    Error::InvalidImage(format!("UDF: {reason}"))
}

/// Tag identifier of a descriptor, after a minimal sanity check.
fn tag(data: &[u8]) -> Option<u16> {
    if data.len() < 16 {
        return None;
    }
    // Die Prüfsumme deckt die Bytes 0 bis 15 ohne Byte 4 ab.
    let sum = data[..16].iter().enumerate().filter(|(i, _)| *i != 4).fold(0u8, |s, (_, b)| s.wrapping_add(*b));
    (sum == data[4]).then(|| u16_at(data, 0))
}

/// Decodes a d-string or file identifier (OSTA compressed unicode).
fn decode_name(data: &[u8]) -> String {
    match data.split_first() {
        Some((8, rest)) => rest.iter().map(|b| char::from(*b)).collect(),
        Some((16, rest)) => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::new(),
    }
}

/// True if the image carries a UDF volume recognition sequence (NSR02 or NSR03).
pub fn detect<R: Read + Seek>(reader: &mut R) -> bool {
    (VRS_FIRST..VRS_LAST).any(|sector| {
        read_at(reader, sector * SECTOR, 8).is_ok_and(|d| matches!(&d[1..6], b"NSR02" | b"NSR03"))
    })
}

/// Location of a file entry inside the partition.
#[derive(Debug, Clone, Copy)]
struct Icb {
    block: u32,
}

/// Contents of a file: either extents on disk or data embedded in its entry.
enum Content {
    Extents(Vec<Extent>),
    Embedded(Vec<u8>),
}

pub struct Volume {
    partition_start: u32,
    root: Icb,
    pub label: String,
}

impl Volume {
    pub fn open<R: Read + Seek>(reader: &mut R) -> Result<Self> {
        let anchor = read_at(reader, ANCHOR_SECTOR * SECTOR, SECTOR as usize)?;
        if tag(&anchor) != Some(2) {
            return Err(invalid("no anchor volume descriptor"));
        }
        let (length, location) = (u32_at(&anchor, 16), u32_at(&anchor, 20));
        let mut partition_start = None;
        let mut file_set = None;
        let mut label = String::new();
        for index in 0..u64::from(length).div_ceil(SECTOR).min(64) {
            let descriptor = read_at(reader, (u64::from(location) + index) * SECTOR, SECTOR as usize)?;
            match tag(&descriptor) {
                Some(TAG_PARTITION) => partition_start = Some(u32_at(&descriptor, 188)),
                Some(TAG_LOGICAL_VOLUME) => {
                    if u32_at(&descriptor, 212) != SECTOR as u32 {
                        return Err(invalid("block size other than 2048 bytes"));
                    }
                    // Der d-string trägt seine Länge im letzten Byte.
                    let identifier = &descriptor[84..212];
                    let used = usize::from(identifier[127]).min(127);
                    label = decode_name(&identifier[..used]);
                    file_set = Some(u32_at(&descriptor, 248 + 4));
                }
                Some(TAG_TERMINATOR) => break,
                _ => {}
            }
        }
        let partition_start = partition_start.ok_or_else(|| invalid("no partition descriptor"))?;
        let file_set = file_set.ok_or_else(|| invalid("no logical volume descriptor"))?;
        let fsd = read_at(reader, u64::from(partition_start + file_set) * SECTOR, SECTOR as usize)?;
        if tag(&fsd) != Some(TAG_FILE_SET) {
            return Err(invalid("no file set descriptor"));
        }
        Ok(Volume { partition_start, root: Icb { block: u32_at(&fsd, 400 + 4) }, label })
    }

    /// Lists the complete tree, directories before their contents.
    pub fn tree<R: Read + Seek>(&self, reader: &mut R) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        let mut visited = HashSet::new();
        let mut pending = vec![(Vec::new(), self.root)];
        while let Some((path, icb)) = pending.pop() {
            if !visited.insert(icb.block) {
                continue;
            }
            let (is_dir, size, content) = self.file_entry(reader, icb)?;
            if !is_dir || size > MAX_DIRECTORY {
                return Err(invalid("broken directory"));
            }
            let data = self.read_content(reader, &content, size)?;
            let mut children = Vec::new();
            for (name, child_icb) in parse_directory(&data)? {
                let (is_dir, size, content) = self.file_entry(reader, child_icb)?;
                let mut child_path = path.clone();
                child_path.push(name);
                if is_dir {
                    pending.push((child_path.clone(), child_icb));
                    children.push(Entry { path: child_path, is_dir: true, size: 0, extents: Vec::new(), embedded: None });
                } else {
                    let (extents, embedded) = match content {
                        Content::Extents(extents) => (extents, None),
                        Content::Embedded(data) => (Vec::new(), Some(data)),
                    };
                    children.push(Entry { path: child_path, is_dir: false, size, extents, embedded });
                }
            }
            // Unterverzeichnisse in Verzeichnisreihenfolge bearbeiten, wie beim ISO-9660-Teil.
            let first_new = pending.len() - children.iter().filter(|c| c.is_dir).count();
            pending[first_new..].reverse();
            entries.append(&mut children);
        }
        Ok(entries)
    }

    /// Reads a file entry: (is directory, size, content).
    fn file_entry<R: Read + Seek>(&self, reader: &mut R, icb: Icb) -> Result<(bool, u64, Content)> {
        let data = read_at(reader, u64::from(self.partition_start + icb.block) * SECTOR, SECTOR as usize)?;
        let (ea_offset, descriptors) = match tag(&data) {
            Some(TAG_FILE_ENTRY) => (168, 176),
            Some(TAG_EXTENDED_FILE_ENTRY) => (208, 216),
            _ => return Err(invalid("broken file entry")),
        };
        let file_type = data[16 + 11];
        let flags = u16_at(&data, 16 + 18);
        let size = u64_at(&data, 56);
        let ea_length = u32_at(&data, ea_offset) as usize;
        let ad_length = u32_at(&data, ea_offset + 4) as usize;
        let start = descriptors + ea_length;
        let ads = data.get(start..start + ad_length).ok_or_else(|| invalid("allocation descriptors out of range"))?;
        let content = match flags & 7 {
            0 => Content::Extents(self.extents(ads, 8)),
            1 => Content::Extents(self.extents(ads, 16)),
            3 => Content::Embedded(ads[..(size as usize).min(ads.len())].to_vec()),
            _ => return Err(invalid("unsupported allocation descriptors")),
        };
        Ok((file_type == 4, size, content))
    }

    /// Short (8 bytes) or long (16 bytes) allocation descriptors to absolute extents.
    fn extents(&self, ads: &[u8], width: usize) -> Vec<Extent> {
        ads.chunks_exact(width)
            .map(|ad| (u32_at(ad, 0), u32_at(ad, 4)))
            // Die oberen zwei Bits geben die Art an, nur belegte Bereiche (0) zählen.
            .take_while(|(length, _)| length & MAX_AD_LENGTH != 0)
            .filter(|(length, _)| length >> 30 == 0)
            .map(|(length, position)| Extent { lba: self.partition_start + position, size: length & MAX_AD_LENGTH })
            .collect()
    }

    fn read_content<R: Read + Seek>(&self, reader: &mut R, content: &Content, size: u64) -> Result<Vec<u8>> {
        match content {
            Content::Embedded(data) => Ok(data.clone()),
            Content::Extents(extents) => {
                let mut data = Vec::with_capacity(size as usize);
                for extent in extents {
                    data.extend(read_at(reader, u64::from(extent.lba) * SECTOR, extent.size as usize)?);
                }
                data.truncate(size as usize);
                Ok(data)
            }
        }
    }
}

/// File identifier descriptors of a directory as (name, entry location),
/// without the parent entry and deleted files.
fn parse_directory(data: &[u8]) -> Result<Vec<(String, Icb)>> {
    let mut children = Vec::new();
    let mut offset = 0;
    while offset + 38 <= data.len() {
        let fid = &data[offset..];
        if tag(fid) != Some(TAG_FILE_IDENTIFIER) {
            return Err(invalid("broken directory entry"));
        }
        let characteristics = fid[18];
        let name_length = usize::from(fid[19]);
        let use_length = usize::from(u16_at(fid, 36));
        let total = (38 + use_length + name_length).next_multiple_of(4);
        let name_start = 38 + use_length;
        let name = fid.get(name_start..name_start + name_length).ok_or_else(|| invalid("directory entry out of range"))?;
        // Bit 2: gelöscht, Bit 3: Verweis auf das übergeordnete Verzeichnis.
        if characteristics & 0x0c == 0 {
            children.push((decode_name(name), Icb { block: u32_at(fid, 20 + 4) }));
        }
        offset += total;
    }
    Ok(children)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_names() {
        assert_eq!(decode_name(b"\x08README.TXT"), "README.TXT");
        assert_eq!(decode_name(b"\x10\x00s\x00o\x00u\x00r\x00c\x00e\x00s"), "sources");
        assert_eq!(decode_name(b""), "");
    }

    #[test]
    fn checks_tag_checksum() {
        let mut descriptor = [0u8; 16];
        descriptor[0] = 2;
        descriptor[4] = 2;
        assert_eq!(tag(&descriptor), Some(2));
        descriptor[4] = 3;
        assert_eq!(tag(&descriptor), None);
    }
}
