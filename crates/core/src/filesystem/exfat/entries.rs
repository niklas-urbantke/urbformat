// SPDX-License-Identifier: GPL-3.0-or-later
//! Directory entries of exFAT (specification sections 6 and 7): volume
//! label, allocation bitmap, up-case table and the entry sets of files and
//! directories, each with its checksums.

pub const ENTRY_SIZE: usize = 32;
/// File names fill 15 UTF-16 units per file name entry.
const NAME_UNITS_PER_ENTRY: usize = 15;
/// Longest file name exFAT allows.
pub const MAX_NAME_UNITS: usize = 255;
/// Longest volume label.
pub const MAX_LABEL_UNITS: usize = 11;

pub const TYPE_BITMAP: u8 = 0x81;
pub const TYPE_UPCASE: u8 = 0x82;
pub const TYPE_LABEL: u8 = 0x83;
pub const TYPE_FILE: u8 = 0x85;
pub const TYPE_STREAM: u8 = 0xc0;
pub const TYPE_NAME: u8 = 0xc1;

pub const ATTR_DIRECTORY: u16 = 0x10;
pub const ATTR_ARCHIVE: u16 = 0x20;

/// GeneralSecondaryFlags: clusters are allocated, the FAT holds the chain.
pub const FLAG_ALLOCATION_POSSIBLE: u8 = 0x01;
/// GeneralSecondaryFlags: the clusters are contiguous, the FAT is not used.
pub const FLAG_NO_FAT_CHAIN: u8 = 0x02;

/// Timestamp as exFAT stores it: DOS date and time, here always UTC.
#[derive(Debug, Clone, Copy)]
pub struct Timestamp {
    pub dos: u32,
}

/// UtcOffset field: valid, offset zero.
const UTC: u8 = 0x80;

pub fn label_entry(label: &[u16]) -> [u8; ENTRY_SIZE] {
    let mut entry = [0u8; ENTRY_SIZE];
    entry[0] = TYPE_LABEL;
    entry[1] = label.len() as u8;
    for (index, unit) in label.iter().take(MAX_LABEL_UNITS).enumerate() {
        entry[2 + 2 * index..4 + 2 * index].copy_from_slice(&unit.to_le_bytes());
    }
    entry
}

pub fn bitmap_entry(first_cluster: u32, length: u64) -> [u8; ENTRY_SIZE] {
    let mut entry = [0u8; ENTRY_SIZE];
    entry[0] = TYPE_BITMAP;
    entry[20..24].copy_from_slice(&first_cluster.to_le_bytes());
    entry[24..32].copy_from_slice(&length.to_le_bytes());
    entry
}

pub fn upcase_entry(checksum: u32, first_cluster: u32, length: u64) -> [u8; ENTRY_SIZE] {
    let mut entry = [0u8; ENTRY_SIZE];
    entry[0] = TYPE_UPCASE;
    entry[4..8].copy_from_slice(&checksum.to_le_bytes());
    entry[20..24].copy_from_slice(&first_cluster.to_le_bytes());
    entry[24..32].copy_from_slice(&length.to_le_bytes());
    entry
}

/// Number of entries the set of a file with this name takes.
pub fn set_length(name: &[u16]) -> usize {
    2 + name.len().div_ceil(NAME_UNITS_PER_ENTRY)
}

/// What an entry set describes.
pub struct SetInfo<'a> {
    pub name: &'a [u16],
    /// Up-cased name, for the name hash.
    pub upcased: &'a [u16],
    pub attributes: u16,
    pub first_cluster: u32,
    pub size: u64,
    pub flags: u8,
    pub time: Timestamp,
}

/// File entry, stream extension and file name entries of one file or
/// directory, with the set checksum filled in.
pub fn entry_set(info: &SetInfo) -> Vec<u8> {
    let count = set_length(info.name);
    let mut set = vec![0u8; count * ENTRY_SIZE];
    let file = &mut set[..ENTRY_SIZE];
    file[0] = TYPE_FILE;
    file[1] = (count - 1) as u8;
    file[4..6].copy_from_slice(&info.attributes.to_le_bytes());
    for field in [8, 12, 16] {
        file[field..field + 4].copy_from_slice(&info.time.dos.to_le_bytes());
    }
    file[22] = UTC;
    file[23] = UTC;
    file[24] = UTC;
    let stream = &mut set[ENTRY_SIZE..2 * ENTRY_SIZE];
    stream[0] = TYPE_STREAM;
    stream[1] = info.flags;
    stream[3] = info.name.len() as u8;
    stream[4..6].copy_from_slice(&name_hash(info.upcased).to_le_bytes());
    stream[8..16].copy_from_slice(&info.size.to_le_bytes());
    stream[20..24].copy_from_slice(&info.first_cluster.to_le_bytes());
    stream[24..32].copy_from_slice(&info.size.to_le_bytes());
    for (index, chunk) in info.name.chunks(NAME_UNITS_PER_ENTRY).enumerate() {
        let entry = &mut set[(2 + index) * ENTRY_SIZE..(3 + index) * ENTRY_SIZE];
        entry[0] = TYPE_NAME;
        for (position, unit) in chunk.iter().enumerate() {
            entry[2 + 2 * position..4 + 2 * position].copy_from_slice(&unit.to_le_bytes());
        }
    }
    let checksum = set_checksum(&set);
    set[2..4].copy_from_slice(&checksum.to_le_bytes());
    set
}

/// SetChecksum over all entries of a set, without the checksum field itself.
pub fn set_checksum(set: &[u8]) -> u16 {
    set.iter()
        .enumerate()
        .filter(|(index, _)| !matches!(index, 2 | 3))
        .fold(0u16, |sum, (_, byte)| sum.rotate_right(1).wrapping_add(u16::from(*byte)))
}

/// NameHash over the up-cased name, byte by byte in little endian.
pub fn name_hash(upcased: &[u16]) -> u16 {
    upcased.iter().flat_map(|unit| unit.to_le_bytes()).fold(0u16, |sum, byte| sum.rotate_right(1).wrapping_add(u16::from(byte)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_valid_entry_set() {
        let name: Vec<u16> = "Ein ziemlich langer Dateiname.txt".encode_utf16().collect();
        let upcased: Vec<u16> = "EIN ZIEMLICH LANGER DATEINAME.TXT".encode_utf16().collect();
        let set = entry_set(&SetInfo {
            name: &name,
            upcased: &upcased,
            attributes: ATTR_ARCHIVE,
            first_cluster: 7,
            size: 12345,
            flags: FLAG_ALLOCATION_POSSIBLE,
            time: Timestamp { dos: 0x5a21_6000 },
        });
        assert_eq!(set.len(), 5 * ENTRY_SIZE, "33 characters need three name entries");
        assert_eq!(set[1], 4);
        assert_eq!(u16::from_le_bytes([set[2], set[3]]), set_checksum(&set));
        assert_eq!(set[ENTRY_SIZE + 3], 33);
        assert_eq!(set[4 * ENTRY_SIZE], TYPE_NAME);
        // Der Hash hängt nur von der Großschreibung ab.
        assert_eq!(u16::from_le_bytes([set[ENTRY_SIZE + 4], set[ENTRY_SIZE + 5]]), name_hash(&upcased));
    }
}
