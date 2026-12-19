// SPDX-License-Identifier: GPL-3.0-or-later
//! The up-case table of exFAT. It maps the same as the NTFS table that is
//! already bundled (both come from Windows), stored compressed as the
//! specification describes in section 7.2.5: a run of characters that map
//! to themselves becomes the marker 0xFFFF followed by the run length.

use super::super::ntfs::upcase;

const COMPRESSION_MARKER: u16 = 0xffff;
/// Shorter runs are cheaper to store as they are.
const MIN_RUN: usize = 3;

pub fn upcase_unit(unit: u16) -> u16 {
    upcase::upcase(unit)
}

/// The compressed table as written to disk.
pub fn table() -> Vec<u8> {
    let mut units = Vec::new();
    let mut index = 0usize;
    while index <= 0xffff {
        let run = (index..=0xffff).take_while(|i| upcase_unit(*i as u16) == *i as u16).count();
        if run >= MIN_RUN {
            units.extend([COMPRESSION_MARKER, run.min(0xffff) as u16]);
            index += run.min(0xffff);
        } else {
            units.push(upcase_unit(index as u16));
            index += 1;
        }
    }
    units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

/// TableChecksum of the up-case table entry.
pub fn checksum(table: &[u8]) -> u32 {
    table.iter().fold(0u32, |sum, byte| sum.rotate_right(1).wrapping_add(u32::from(*byte)))
}

/// Expands a stored table again, the tests compare it with the mapping.
#[cfg(test)]
fn expand(table: &[u8]) -> Vec<u16> {
    let mut map = Vec::with_capacity(0x10000);
    let mut units = table.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    while let Some(unit) = units.next() {
        if unit == COMPRESSION_MARKER
            && let Some(run) = units.next()
        {
            let start = map.len();
            map.extend((start..start + usize::from(run)).map(|i| i as u16));
        } else {
            map.push(unit);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_table_expands_to_the_full_mapping() {
        let table = table();
        assert!(table.len() < 8 * 1024, "compressed to {} bytes", table.len());
        let map = expand(&table);
        assert_eq!(map.len(), 0x10000);
        assert!((0..=0xffffu32).all(|i| map[i as usize] == upcase_unit(i as u16)));
        assert_eq!(map[usize::from(b'a')], u16::from(b'A'));
        assert_eq!(map[0xe4], 0xc4);
    }
}
