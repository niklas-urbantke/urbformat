// SPDX-License-Identifier: GPL-3.0-or-later
//! Rock Ridge extensions (IEEE P1282, on top of SUSP P1281): long file names
//! with upper and lower case, symbolic links and relocated directories.

/// What the Rock Ridge entries of one directory record say.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Attributes {
    pub name: Option<String>,
    pub is_symlink: bool,
    /// Placeholder for a directory that was moved because of the depth limit (CL).
    pub child_link: Option<u32>,
    /// The moved directory itself, listed in its temporary place (RE).
    pub relocated: bool,
}

/// Continuation area: more entries that did not fit into the record (CE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Continuation {
    pub lba: u32,
    pub offset: u32,
    pub length: u32,
}

/// Whether the root's "." record announces SUSP, and how many bytes to skip
/// at the start of each system use area.
pub fn susp_skip(system_use: &[u8]) -> Option<u8> {
    let entry = system_use.get(..7)?;
    (entry[0..2] == *b"SP" && entry[4] == 0xbe && entry[5] == 0xef).then_some(entry[6])
}

/// Reads the entries of one system use area into `attributes`, returns a
/// continuation area if there is one.
pub fn parse(area: &[u8], attributes: &mut Attributes) -> Option<Continuation> {
    let mut continuation = None;
    let mut offset = 0;
    while offset + 4 <= area.len() {
        let signature = &area[offset..offset + 2];
        let length = area[offset + 2] as usize;
        if length < 4 || offset + length > area.len() {
            break;
        }
        let body = &area[offset + 4..offset + length];
        match signature {
            b"NM" if !body.is_empty() => {
                let flags = body[0];
                // Flags 0x02 und 0x04 stehen für "." und "..", die brauchen keinen Namen.
                if flags & 0x06 == 0 {
                    attributes.name.get_or_insert_with(String::new).push_str(&String::from_utf8_lossy(&body[1..]));
                }
            }
            b"SL" => attributes.is_symlink = true,
            b"CL" if body.len() >= 4 => {
                attributes.child_link = Some(u32::from_le_bytes([body[0], body[1], body[2], body[3]]));
            }
            b"RE" => attributes.relocated = true,
            b"CE" if body.len() >= 24 => {
                let le = |i: usize| u32::from_le_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]);
                continuation = Some(Continuation { lba: le(0), offset: le(8), length: le(16) });
            }
            b"ST" => break,
            _ => {}
        }
        offset += length;
    }
    continuation
}

#[cfg(test)]
pub(crate) fn entry(signature: &[u8; 2], body: &[u8]) -> Vec<u8> {
    let mut entry = vec![signature[0], signature[1], (4 + body.len()) as u8, 1];
    entry.extend_from_slice(body);
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_name_split_over_entries() {
        let mut area = entry(b"NM", b"\x01Long-file-");
        area.extend(entry(b"NM", b"\x00name.txt"));
        let mut attributes = Attributes::default();
        assert_eq!(parse(&area, &mut attributes), None);
        assert_eq!(attributes.name.as_deref(), Some("Long-file-name.txt"));
    }

    #[test]
    fn recognises_symlinks_relocation_and_continuation() {
        let mut area = entry(b"SL", b"\x00\x00\x01.");
        area.extend(entry(b"RE", b""));
        let mut ce = Vec::new();
        for value in [30u32, 0, 100, 0, 64, 0] {
            ce.extend_from_slice(&value.to_le_bytes());
        }
        area.extend(entry(b"CE", &ce));
        let mut attributes = Attributes::default();
        let continuation = parse(&area, &mut attributes);
        assert!(attributes.is_symlink && attributes.relocated);
        assert_eq!(continuation, Some(Continuation { lba: 30, offset: 100, length: 64 }));
    }

    #[test]
    fn detects_susp_announcement() {
        assert_eq!(susp_skip(&[b'S', b'P', 7, 1, 0xbe, 0xef, 0]), Some(0));
        assert_eq!(susp_skip(b"NM\x05\x01\x00"), None);
    }
}
