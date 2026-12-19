// SPDX-License-Identifier: GPL-3.0-or-later
//! MFT records, attributes and mapping pairs (run lists).
//!
//! Layout as in ntfs-3g's layout.h and as mkntfs writes it: header with
//! update sequence array at 0x30, attributes from 0x38, sorted by type and
//! name, closed by 0xffffffff.

use crate::{Error, Result};

pub const RECORD_SIZE: usize = 1024;
pub const SECTOR: usize = 512;
const USA_OFFSET: usize = 0x30;
const FIRST_ATTRIBUTE: usize = 0x38;
const END_MARKER: usize = 8;
/// Update sequence number written into every sector end.
const USN: u16 = 1;

pub const AT_STANDARD_INFORMATION: u32 = 0x10;
pub const AT_FILE_NAME: u32 = 0x30;
pub const AT_SECURITY_DESCRIPTOR: u32 = 0x50;
pub const AT_VOLUME_NAME: u32 = 0x60;
pub const AT_VOLUME_INFORMATION: u32 = 0x70;
pub const AT_DATA: u32 = 0x80;
pub const AT_INDEX_ROOT: u32 = 0x90;
pub const AT_INDEX_ALLOCATION: u32 = 0xa0;
pub const AT_BITMAP: u32 = 0xb0;

pub const RECORD_IN_USE: u16 = 0x01;
pub const RECORD_IS_DIRECTORY: u16 = 0x02;
pub const RECORD_IS_4: u16 = 0x04;
pub const RECORD_IS_VIEW_INDEX: u16 = 0x08;

/// A contiguous piece of an attribute's data; `lcn` is `None` for sparse runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub lcn: Option<u64>,
    pub length: u64,
}

#[derive(Debug, Clone)]
pub enum Value {
    Resident(Vec<u8>),
    NonResident { runs: Vec<Run>, allocated: u64, size: u64, initialized: u64 },
}

impl Value {
    /// Non-resident data in one run, fully initialized.
    pub fn extent(lcn: u64, clusters: u64, size: u64, cluster_size: u64) -> Self {
        Value::NonResident {
            runs: vec![Run { lcn: Some(lcn), length: clusters }],
            allocated: clusters * cluster_size,
            size,
            initialized: size,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Attribute {
    pub kind: u32,
    pub name: &'static str,
    pub value: Value,
    /// Set for $FILE_NAME, which directories index.
    pub indexed: bool,
}

impl Attribute {
    pub fn resident(kind: u32, name: &'static str, value: Vec<u8>) -> Self {
        Attribute { kind, name, value: Value::Resident(value), indexed: false }
    }

    pub fn non_resident(kind: u32, name: &'static str, value: Value) -> Self {
        Attribute { kind, name, value, indexed: false }
    }

    fn name_units(&self) -> Vec<u16> {
        self.name.encode_utf16().collect()
    }

    /// Size of the encoded attribute, a multiple of 8.
    pub fn encoded_size(&self) -> usize {
        let name = 2 * self.name_units().len();
        match &self.value {
            Value::Resident(value) => ((0x18 + name).next_multiple_of(8) + value.len()).next_multiple_of(8),
            Value::NonResident { runs, .. } => ((0x40 + name).next_multiple_of(8) + encode_runs(runs).len()).next_multiple_of(8),
        }
    }

    fn encode(&self, instance: u16) -> Vec<u8> {
        let name = self.name_units();
        let mut out = vec![0u8; self.encoded_size()];
        out[0..4].copy_from_slice(&self.kind.to_le_bytes());
        let length = out.len() as u32;
        out[4..8].copy_from_slice(&length.to_le_bytes());
        out[9] = name.len() as u8;
        out[14..16].copy_from_slice(&instance.to_le_bytes());
        match &self.value {
            Value::Resident(value) => {
                let value_offset = (0x18 + 2 * name.len()).next_multiple_of(8);
                out[10..12].copy_from_slice(&0x18u16.to_le_bytes());
                out[0x10..0x14].copy_from_slice(&(value.len() as u32).to_le_bytes());
                out[0x14..0x16].copy_from_slice(&(value_offset as u16).to_le_bytes());
                out[0x16] = u8::from(self.indexed);
                write_units(&mut out[0x18..], &name);
                out[value_offset..value_offset + value.len()].copy_from_slice(value);
            }
            Value::NonResident { runs, allocated, size, initialized } => {
                let pairs_offset = (0x40 + 2 * name.len()).next_multiple_of(8);
                let clusters: u64 = runs.iter().map(|r| r.length).sum();
                out[8] = 1;
                out[10..12].copy_from_slice(&0x40u16.to_le_bytes());
                out[0x18..0x20].copy_from_slice(&clusters.saturating_sub(1).to_le_bytes());
                out[0x20..0x22].copy_from_slice(&(pairs_offset as u16).to_le_bytes());
                out[0x28..0x30].copy_from_slice(&allocated.to_le_bytes());
                out[0x30..0x38].copy_from_slice(&size.to_le_bytes());
                out[0x38..0x40].copy_from_slice(&initialized.to_le_bytes());
                write_units(&mut out[0x40..], &name);
                let pairs = encode_runs(runs);
                out[pairs_offset..pairs_offset + pairs.len()].copy_from_slice(&pairs);
            }
        }
        out
    }
}

fn write_units(out: &mut [u8], units: &[u16]) {
    for (index, unit) in units.iter().enumerate() {
        out[2 * index..2 * index + 2].copy_from_slice(&unit.to_le_bytes());
    }
}

/// Smallest number of bytes that holds `value` as signed little-endian number.
fn signed_bytes(value: i64) -> usize {
    (1..=8).find(|&n| {
        let bits = 8 * n as u32;
        bits == 64 || (-(1i64 << (bits - 1))..(1i64 << (bits - 1))).contains(&value)
    })
    .unwrap()
}

/// Mapping pairs: per run a header byte (sizes of length and offset), the
/// length and the LCN relative to the previous run; closed by a zero byte.
pub fn encode_runs(runs: &[Run]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut previous = 0i64;
    for run in runs {
        let length = run.length as i64;
        let length_bytes = signed_bytes(length);
        let (offset, offset_bytes) = match run.lcn {
            Some(lcn) => {
                let delta = lcn as i64 - previous;
                previous = lcn as i64;
                (delta, signed_bytes(delta))
            }
            None => (0, 0),
        };
        out.push((length_bytes | (offset_bytes << 4)) as u8);
        out.extend_from_slice(&length.to_le_bytes()[..length_bytes]);
        out.extend_from_slice(&offset.to_le_bytes()[..offset_bytes]);
    }
    out.push(0);
    out
}

/// Protects a multi-sector structure: the last two bytes of every sector
/// move into the update sequence array and are replaced by the USN.
pub fn apply_fixups(buffer: &mut [u8], usa_offset: usize) {
    let sectors = buffer.len() / SECTOR;
    buffer[usa_offset..usa_offset + 2].copy_from_slice(&USN.to_le_bytes());
    for sector in 1..=sectors {
        let end = sector * SECTOR - 2;
        let saved = [buffer[end], buffer[end + 1]];
        buffer[usa_offset + 2 * sector..usa_offset + 2 * sector + 2].copy_from_slice(&saved);
        buffer[end..end + 2].copy_from_slice(&USN.to_le_bytes());
    }
}

pub struct Record {
    pub number: u32,
    pub sequence: u16,
    pub flags: u16,
    pub links: u16,
    pub attributes: Vec<Attribute>,
}

impl Record {
    /// Space left for attributes in an empty record.
    pub const CAPACITY: usize = RECORD_SIZE - FIRST_ATTRIBUTE - END_MARKER;

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut attributes: Vec<&Attribute> = self.attributes.iter().collect();
        // Attribute müssen nach Typ und Name sortiert sein, unbenannte zuerst.
        attributes.sort_by_key(|a| (a.kind, a.name_units().iter().map(|u| super::upcase::upcase(*u)).collect::<Vec<_>>()));
        let mut out = vec![0u8; RECORD_SIZE];
        out[0..4].copy_from_slice(b"FILE");
        out[4..6].copy_from_slice(&(USA_OFFSET as u16).to_le_bytes());
        out[6..8].copy_from_slice(&((1 + RECORD_SIZE / SECTOR) as u16).to_le_bytes());
        out[0x10..0x12].copy_from_slice(&self.sequence.to_le_bytes());
        out[0x12..0x14].copy_from_slice(&self.links.to_le_bytes());
        out[0x14..0x16].copy_from_slice(&(FIRST_ATTRIBUTE as u16).to_le_bytes());
        out[0x16..0x18].copy_from_slice(&self.flags.to_le_bytes());
        out[0x1c..0x20].copy_from_slice(&(RECORD_SIZE as u32).to_le_bytes());
        out[0x2c..0x30].copy_from_slice(&self.number.to_le_bytes());
        let mut offset = FIRST_ATTRIBUTE;
        for (instance, attribute) in attributes.iter().enumerate() {
            let encoded = attribute.encode(instance as u16);
            if offset + encoded.len() + END_MARKER > RECORD_SIZE {
                return Err(Error::Unsupported(format!("MFT record {} too small for its attributes", self.number)));
            }
            out[offset..offset + encoded.len()].copy_from_slice(&encoded);
            offset += encoded.len();
        }
        out[offset..offset + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        offset += END_MARKER;
        out[0x18..0x1c].copy_from_slice(&(offset as u32).to_le_bytes());
        out[0x28..0x2a].copy_from_slice(&(attributes.len() as u16).to_le_bytes());
        apply_fixups(&mut out, USA_OFFSET);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_runs_like_ntfs_3g() {
        // Werte aus einem mkntfs-Image: ein Lauf von 7 Clustern ab LCN 4.
        assert_eq!(encode_runs(&[Run { lcn: Some(4), length: 7 }]), [0x11, 7, 4, 0]);
        // Länge 0x80 braucht zwei Bytes, weil das Vorzeichenbit gesetzt wäre.
        assert_eq!(encode_runs(&[Run { lcn: Some(0x8000), length: 0x80 }]), [0x32, 0x80, 0, 0, 0x80, 0, 0]);
        assert_eq!(encode_runs(&[Run { lcn: None, length: 65535 }]), [0x03, 0xff, 0xff, 0, 0]);
        assert_eq!(encode_runs(&[Run { lcn: Some(10), length: 1 }, Run { lcn: Some(4), length: 1 }]), [0x11, 1, 10, 0x11, 1, 0xfa, 0]);
    }

    #[test]
    fn record_has_fixups_and_end_marker() {
        let record = Record {
            number: 3,
            sequence: 3,
            flags: RECORD_IN_USE,
            links: 1,
            attributes: vec![Attribute::resident(AT_DATA, "", vec![]), Attribute::resident(AT_STANDARD_INFORMATION, "", vec![0; 48])],
        };
        let data = record.encode().unwrap();
        assert_eq!(&data[0..4], b"FILE");
        assert_eq!(&data[510..512], &USN.to_le_bytes());
        assert_eq!(u32::from_le_bytes(data[0x38..0x3c].try_into().unwrap()), AT_STANDARD_INFORMATION, "sorted by type");
        let used = u32::from_le_bytes(data[0x18..0x1c].try_into().unwrap()) as usize;
        assert_eq!(used, 0x38 + 72 + 24 + 8);
        assert_eq!(&data[used - 8..used - 4], &[0xff; 4]);
    }
}
