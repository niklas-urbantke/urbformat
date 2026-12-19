// SPDX-License-Identifier: GPL-3.0-or-later
//! Short names (8.3) and long file names (VFAT) for directory entries.

use std::collections::HashSet;

const SFN_SPECIAL: &str = "!#$%&'()-@^_`{}~";
/// Byte 12 of an entry: base name or extension is stored in lower case
/// (understood by Windows and Linux, avoids long name entries).
pub const LOWER_BASE: u8 = 0x08;
pub const LOWER_EXTENSION: u8 = 0x10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryName {
    pub short: [u8; 11],
    pub case_flags: u8,
    /// UTF-16 long name, `None` if the short name is enough.
    pub long: Option<Vec<u16>>,
}

fn valid_sfn_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || SFN_SPECIAL.contains(c)
}

fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot + 1..]),
        _ => (name, ""),
    }
}

fn padded(base: &str, extension: &str) -> [u8; 11] {
    let mut short = [b' '; 11];
    for (target, byte) in short[..8].iter_mut().zip(base.bytes()) {
        *target = byte;
    }
    for (target, byte) in short[8..].iter_mut().zip(extension.bytes()) {
        *target = byte;
    }
    short
}

/// Name that fits 8.3 as it is, in one case per part: no long name needed.
fn exact_short_name(name: &str) -> Option<([u8; 11], u8)> {
    let (base, extension) = split_extension(name);
    let fits = (1..=8).contains(&base.len())
        && extension.len() <= 3
        && !(name.contains('.') && extension.is_empty())
        && base.chars().chain(extension.chars()).all(valid_sfn_char);
    if !fits {
        return None;
    }
    let case_of = |part: &str, flag: u8| {
        let has_lower = part.chars().any(|c| c.is_ascii_lowercase());
        let has_upper = part.chars().any(|c| c.is_ascii_uppercase());
        match (has_lower, has_upper) {
            (true, true) => None,
            (true, false) => Some(flag),
            _ => Some(0),
        }
    };
    let flags = case_of(base, LOWER_BASE)? | case_of(extension, LOWER_EXTENSION)?;
    Some((padded(&base.to_ascii_uppercase(), &extension.to_ascii_uppercase()), flags))
}

fn clean(part: &str) -> String {
    part.chars()
        .filter(|c| *c != ' ' && *c != '.')
        .map(|c| if valid_sfn_char(c.to_ascii_uppercase()) { c.to_ascii_uppercase() } else { '_' })
        .collect()
}

/// Picks the names for a new entry. `taken` holds the short names already
/// used in the directory and receives the new one.
pub fn entry_name(name: &str, taken: &mut HashSet<[u8; 11]>) -> EntryName {
    if let Some((short, case_flags)) = exact_short_name(name)
        && taken.insert(short)
    {
        return EntryName { short, case_flags, long: None };
    }
    // Wie Windows: die ersten Zeichen des Namens mit ~1, ~2 und so weiter.
    let (base, extension) = split_extension(name);
    let base = clean(base);
    let base = if base.is_empty() { "_".to_string() } else { base };
    let extension: String = clean(extension).chars().take(3).collect();
    let short = (1u32..)
        .map(|number| {
            let tail = format!("~{number}");
            let prefix: String = base.chars().take(8 - tail.len()).collect();
            padded(&format!("{prefix}{tail}"), &extension)
        })
        .find(|candidate| !taken.contains(candidate))
        .expect("there is always a free number");
    taken.insert(short);
    EntryName { short, case_flags: 0, long: Some(name.encode_utf16().collect()) }
}

/// Checksum of the short name, stored in every long name entry.
pub fn checksum(short: &[u8; 11]) -> u8 {
    short.iter().fold(0u8, |sum, &byte| sum.rotate_right(1).wrapping_add(byte))
}

/// Long name entries in the order they are stored: the last part first.
pub fn long_name_entries(long: &[u16], short: &[u8; 11]) -> Vec<[u8; 32]> {
    let sum = checksum(short);
    let parts: Vec<&[u16]> = long.chunks(13).collect();
    let count = parts.len();
    parts
        .iter()
        .enumerate()
        .rev()
        .map(|(index, part)| {
            let mut units = [0xffffu16; 13];
            units[..part.len()].copy_from_slice(part);
            if part.len() < 13 {
                units[part.len()] = 0;
            }
            let mut entry = [0u8; 32];
            entry[0] = (index + 1) as u8 | if index + 1 == count { 0x40 } else { 0 };
            entry[11] = 0x0f;
            entry[13] = sum;
            let slots = (1..11).step_by(2).chain((14..26).step_by(2)).chain((28..32).step_by(2));
            for (slot, unit) in slots.zip(units) {
                entry[slot..slot + 2].copy_from_slice(&unit.to_le_bytes());
            }
            entry
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str, taken: &mut HashSet<[u8; 11]>) -> EntryName {
        entry_name(text, taken)
    }

    #[test]
    fn short_names_without_long_entry() {
        let mut taken = HashSet::new();
        let upper = name("BOOTX64.EFI", &mut taken);
        assert_eq!((&upper.short, upper.case_flags, upper.long.is_none()), (b"BOOTX64 EFI", 0, true));
        let lower = name("grub.cfg", &mut taken);
        assert_eq!((&lower.short, lower.case_flags), (b"GRUB    CFG", LOWER_BASE | LOWER_EXTENSION));
        assert!(lower.long.is_none());
    }

    #[test]
    fn long_names_get_numbered_short_names() {
        let mut taken = HashSet::new();
        let first = name("Long file name.txt", &mut taken);
        let second = name("Long file other.txt", &mut taken);
        let mixed = name("ReadMe.txt", &mut taken);
        assert_eq!(&first.short, b"LONGFI~1TXT");
        assert_eq!(&second.short, b"LONGFI~2TXT");
        assert_eq!(&mixed.short, b"README~1TXT");
        assert!(mixed.long.is_some());
        let dotted = name("vmlinuz-6.1.0", &mut taken);
        assert_eq!(&dotted.short, b"VMLINU~10  ");
    }

    #[test]
    fn checksum_matches_reference() {
        // Unabhängig nachgerechnet mit der Formel der FAT-Spezifikation.
        assert_eq!(checksum(b"LONGFI~1TXT"), 0xd4);
    }

    #[test]
    fn long_entries_are_ordered_and_terminated() {
        let long: Vec<u16> = "A name of 14ch".encode_utf16().collect();
        let entries = long_name_entries(&long, b"ANAMEO~1   ");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0][0], 0x42);
        assert_eq!(entries[1][0], 0x01);
        assert_eq!(&entries[0][1..3], &[b'h', 0]);
        assert_eq!(&entries[0][3..5], &[0, 0]);
        assert_eq!(&entries[0][5..7], &[0xff, 0xff]);
    }
}
