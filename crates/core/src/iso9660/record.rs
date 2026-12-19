// SPDX-License-Identifier: GPL-3.0-or-later
//! Directory records of ISO 9660 (ECMA-119, section 9.1).

/// Smallest possible record: 33 bytes header plus one byte name.
const MIN_RECORD: usize = 34;

const FLAG_DIRECTORY: u8 = 0x02;
/// Set on every extent of a file except the last one.
const FLAG_MULTI_EXTENT: u8 = 0x80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record<'a> {
    pub lba: u32,
    pub size: u32,
    pub is_dir: bool,
    pub multi_extent: bool,
    /// Raw file identifier: 0x00 for ".", 0x01 for "..".
    pub identifier: &'a [u8],
    /// System use area, holds the Rock Ridge entries.
    pub system_use: &'a [u8],
}

impl Record<'_> {
    pub fn is_self_or_parent(&self) -> bool {
        self.identifier == [0] || self.identifier == [1]
    }
}

/// Parses one record. `None` for padding at the end of a sector or broken data.
pub fn parse(data: &[u8]) -> Option<Record<'_>> {
    let length = *data.first()? as usize;
    if length < MIN_RECORD || length > data.len() {
        return None;
    }
    let data = &data[..length];
    let name_length = data[32] as usize;
    let name_end = 33 + name_length;
    if name_end > length {
        return None;
    }
    // Nach einem Namen mit gerader Länge folgt ein Füllbyte.
    let system_use_start = name_end + usize::from(name_length % 2 == 0);
    Some(Record {
        lba: u32::from_le_bytes(data[2..6].try_into().ok()?),
        size: u32::from_le_bytes(data[10..14].try_into().ok()?),
        is_dir: data[25] & FLAG_DIRECTORY != 0,
        multi_extent: data[25] & FLAG_MULTI_EXTENT != 0,
        identifier: &data[33..name_end],
        system_use: data.get(system_use_start..).unwrap_or(&[]),
    })
}

/// Iterates over all records of a directory. Records never cross a sector
/// boundary: a zero length byte means the rest of the sector is padding.
pub fn iterate(directory: &[u8], sector: usize) -> impl Iterator<Item = Record<'_>> {
    let mut offset = 0;
    std::iter::from_fn(move || {
        while offset < directory.len() {
            let length = directory[offset] as usize;
            if length == 0 {
                offset = (offset / sector + 1) * sector;
                continue;
            }
            let record = parse(&directory[offset..]);
            offset += length;
            if record.is_some() {
                return record;
            }
        }
        None
    })
}

/// Plain ISO 9660 name: drops the version suffix ";1" and a trailing dot.
pub fn plain_name(identifier: &[u8]) -> String {
    let text = String::from_utf8_lossy(identifier);
    let text = text.split(';').next().unwrap_or_default();
    text.strip_suffix('.').unwrap_or(text).to_string()
}

/// Joliet name: UCS-2 big endian, also with version suffix.
pub fn joliet_name(identifier: &[u8]) -> String {
    let units: Vec<u16> = identifier.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    let text = text.split(';').next().unwrap_or_default();
    text.strip_suffix('.').unwrap_or(text).to_string()
}

#[cfg(test)]
pub(crate) fn build(lba: u32, size: u32, flags: u8, identifier: &[u8], system_use: &[u8]) -> Vec<u8> {
    let padding = usize::from(identifier.len() % 2 == 0);
    let length = 33 + identifier.len() + padding + system_use.len();
    let mut record = vec![0u8; length];
    record[0] = length as u8;
    record[2..6].copy_from_slice(&lba.to_le_bytes());
    record[6..10].copy_from_slice(&lba.to_be_bytes());
    record[10..14].copy_from_slice(&size.to_le_bytes());
    record[14..18].copy_from_slice(&size.to_be_bytes());
    record[25] = flags;
    record[32] = identifier.len() as u8;
    record[33..33 + identifier.len()].copy_from_slice(identifier);
    record[33 + identifier.len() + padding..].copy_from_slice(system_use);
    record
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_record_fields() {
        let data = build(20, 4096, FLAG_DIRECTORY, b"BOOT", b"NM");
        let record = parse(&data).unwrap();
        assert_eq!((record.lba, record.size, record.is_dir), (20, 4096, true));
        assert_eq!(record.identifier, b"BOOT");
        assert_eq!(record.system_use, b"NM");
    }

    #[test]
    fn skips_sector_padding() {
        let mut directory = vec![0u8; 4096];
        let first = build(1, 1, 0, b"A.TXT;1", &[]);
        let second = build(2, 2, 0, b"B.TXT;1", &[]);
        directory[..first.len()].copy_from_slice(&first);
        directory[2048..2048 + second.len()].copy_from_slice(&second);
        let names: Vec<String> = iterate(&directory, 2048).map(|r| plain_name(r.identifier)).collect();
        assert_eq!(names, ["A.TXT", "B.TXT"]);
    }

    #[test]
    fn cleans_up_names() {
        assert_eq!(plain_name(b"README.TXT;1"), "README.TXT");
        assert_eq!(plain_name(b"NOEXT.;1"), "NOEXT");
        assert_eq!(joliet_name(&[0, b'a', 0, b'.', 0, b'b', 0, b';', 0, b'1']), "a.b");
    }
}
