// SPDX-License-Identifier: GPL-3.0-or-later
//! The $UpCase table: upper case for every UTF-16 unit. Directory indexes are
//! sorted with it, so writer and table must agree.

/// As mkntfs writes it, see docs/THIRD_PARTY.md.
pub const TABLE: &[u8] = include_bytes!("../../../assets/ntfs/upcase.bin");
/// $UpCase:$Info, checksum and version of the table (since Windows 8).
pub const INFO: &[u8] = include_bytes!("../../../assets/ntfs/upcase_info.bin");

pub fn upcase(unit: u16) -> u16 {
    let index = 2 * unit as usize;
    u16::from_le_bytes([TABLE[index], TABLE[index + 1]])
}

/// Sort key of a file name in a directory index (COLLATION_FILE_NAME):
/// case-insensitive first, exact spelling as tie breaker.
pub fn collation_key(name: &[u16]) -> (Vec<u16>, Vec<u16>) {
    (name.iter().map(|u| upcase(*u)).collect(), name.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upcases() {
        assert_eq!(TABLE.len(), 65536 * 2);
        assert_eq!(upcase(u16::from(b'a')), u16::from(b'A'));
        assert_eq!(upcase(0x00e4), 0x00c4, "ä");
        assert_eq!(upcase(u16::from(b'1')), u16::from(b'1'));
    }
}
