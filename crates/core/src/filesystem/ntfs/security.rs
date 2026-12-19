// SPDX-License-Identifier: GPL-3.0-or-later
//! Security descriptors. System files use the descriptors mkntfs creates
//! (ids 0x100 and 0x101 in $Secure, plus $SECURITY_DESCRIPTOR attributes).
//! Copied files and directories share one more descriptor with the rights
//! the root directory of a drive formatted by Windows hands down, so that
//! everybody can read the stick, not only administrators.

use super::index::{self, COLLATION_NTOFS_SECURITY_HASH, COLLATION_NTOFS_ULONG};

/// $SECURITY_DESCRIPTOR of $Volume and the reserved records 12 to 15.
pub const SYSTEM_SD: &[u8] = include_bytes!("../../../assets/ntfs/system_sd.bin");
/// Read-only variant for $AttrDef and $Boot.
pub const SYSTEM_SD_READONLY: &[u8] = include_bytes!("../../../assets/ntfs/system_sd_readonly.bin");
/// $SECURITY_DESCRIPTOR of the root directory.
pub const ROOT_SD: &[u8] = include_bytes!("../../../assets/ntfs/root_sd.bin");
/// The first $SDS entries (ids 0x100 and 0x101), as mkntfs writes them.
const SDS_HEAD: &[u8] = include_bytes!("../../../assets/ntfs/sds_head.bin");

pub const SYSTEM_ID: u32 = 0x100;
pub const SYSTEM_INDEX_ID: u32 = 0x101;
/// Security id of every copied file and directory.
pub const USER_ID: u32 = 0x102;
/// $SDS keeps a mirror of every 256 KiB block right behind it.
const SDS_BLOCK: usize = 0x40000;

const ACCESS_FULL: u32 = 0x001f_01ff;
const ACCESS_MODIFY: u32 = 0x0013_01bf;
const ACCESS_READ_EXECUTE: u32 = 0x0012_00a9;
/// Object and container inherit, inherited.
const ACE_INHERITED: u8 = 0x13;

fn sid(sub_authorities: &[u32]) -> Vec<u8> {
    let mut out = vec![1, sub_authorities.len() as u8, 0, 0, 0, 0, 0, 5];
    for sub in sub_authorities {
        out.extend_from_slice(&sub.to_le_bytes());
    }
    out
}

fn administrators() -> Vec<u8> {
    sid(&[32, 544])
}

fn system() -> Vec<u8> {
    sid(&[18])
}

/// Self-relative descriptor: owner Administrators, group SYSTEM, DACL with
/// full access for administrators and SYSTEM, modify for authenticated
/// users and read for users, as Windows sets it on a freshly formatted drive.
pub fn user_sd() -> Vec<u8> {
    let aces: Vec<(u32, Vec<u8>)> = vec![
        (ACCESS_FULL, administrators()),
        (ACCESS_FULL, system()),
        (ACCESS_MODIFY, sid(&[11])),
        (ACCESS_READ_EXECUTE, sid(&[32, 545])),
    ];
    let mut acl = vec![2, 0, 0, 0, aces.len() as u8, 0, 0, 0];
    for (mask, trustee) in &aces {
        let size = 8 + trustee.len();
        acl.extend_from_slice(&[0, ACE_INHERITED]);
        acl.extend_from_slice(&(size as u16).to_le_bytes());
        acl.extend_from_slice(&mask.to_le_bytes());
        acl.extend_from_slice(trustee);
    }
    let acl_size = acl.len() as u16;
    acl[2..4].copy_from_slice(&acl_size.to_le_bytes());
    let owner = administrators();
    let group = system();
    let mut out = vec![0u8; 0x14];
    out[0] = 1;
    // SE_SELF_RELATIVE | SE_DACL_PRESENT, dazu SE_DACL_AUTO_INHERITED wie bei Windows.
    out[2..4].copy_from_slice(&0x8404u16.to_le_bytes());
    let owner_offset = 0x14 + acl.len();
    let group_offset = owner_offset + owner.len();
    out[4..8].copy_from_slice(&(owner_offset as u32).to_le_bytes());
    out[8..12].copy_from_slice(&(group_offset as u32).to_le_bytes());
    out[16..20].copy_from_slice(&0x14u32.to_le_bytes());
    out.extend(acl);
    out.extend(owner);
    out.extend(group);
    out
}

/// Hash over the descriptor as NTFS keys it in $SDH.
fn hash(descriptor: &[u8]) -> u32 {
    descriptor
        .chunks_exact(4)
        .fold(0u32, |h, word| h.rotate_left(3).wrapping_add(u32::from_le_bytes(word.try_into().unwrap())))
}

/// Header of an $SDS entry: hash, id, offset in $SDS, length with header.
fn sds_header(entry: &[u8]) -> (u32, u32, u64, u32) {
    (
        u32::from_le_bytes(entry[0..4].try_into().unwrap()),
        u32::from_le_bytes(entry[4..8].try_into().unwrap()),
        u64::from_le_bytes(entry[8..16].try_into().unwrap()),
        u32::from_le_bytes(entry[16..20].try_into().unwrap()),
    )
}

pub struct Secure {
    /// Contents of $Secure:$SDS.
    pub sds: Vec<u8>,
    pub sdh_root: Vec<u8>,
    pub sii_root: Vec<u8>,
}

/// Builds $SDS with the two mkntfs entries and the one for copied files,
/// and the two view indexes over it.
pub fn secure() -> Secure {
    let mut first = SDS_HEAD.to_vec();
    first.resize(first.len().next_multiple_of(16), 0);
    let descriptor = user_sd();
    let offset = first.len();
    first.extend_from_slice(&hash(&descriptor).to_le_bytes());
    first.extend_from_slice(&USER_ID.to_le_bytes());
    first.extend_from_slice(&(offset as u64).to_le_bytes());
    first.extend_from_slice(&((20 + descriptor.len()) as u32).to_le_bytes());
    first.extend_from_slice(&descriptor);

    let mut headers = Vec::new();
    let mut position = 0;
    while position + 20 <= first.len() {
        let header = sds_header(&first[position..]);
        if header.3 == 0 {
            break;
        }
        headers.push(header);
        position += (header.3 as usize).next_multiple_of(16);
    }
    let data = |&(hash, id, offset, length): &(u32, u32, u64, u32)| {
        let mut out = Vec::with_capacity(20);
        out.extend_from_slice(&hash.to_le_bytes());
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&length.to_le_bytes());
        out
    };
    let mut sii: Vec<_> = headers.clone();
    sii.sort_by_key(|h| h.1);
    let sii_entries = sii.iter().map(|h| view_entry_sii(h.1, &data(h))).collect();
    let mut sdh: Vec<_> = headers.clone();
    sdh.sort_by_key(|h| (h.0, h.1));
    let sdh_entries = sdh
        .iter()
        .map(|h| {
            let mut key = h.0.to_le_bytes().to_vec();
            key.extend_from_slice(&h.1.to_le_bytes());
            let mut entry = index::view_entry(&key, &data(h));
            // Die Füllbytes hinter den Daten sind bei Windows und mkntfs ein „II“.
            let length = entry.len();
            entry[length - 4..].copy_from_slice(&0x0049_0049u32.to_le_bytes());
            entry
        })
        .collect();

    let mut sds = first.clone();
    sds.resize(SDS_BLOCK, 0);
    sds.extend_from_slice(&first);
    Secure {
        sds,
        sdh_root: index::build(0, COLLATION_NTOFS_SECURITY_HASH, sdh_entries, usize::MAX, usize::MAX).root,
        sii_root: index::build(0, COLLATION_NTOFS_ULONG, sii_entries, usize::MAX, usize::MAX).root,
    }
}

fn view_entry_sii(id: u32, data: &[u8]) -> Vec<u8> {
    index::view_entry(&id.to_le_bytes(), data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_matches_mkntfs() {
        let (stored, _, _, length) = sds_header(SDS_HEAD);
        assert_eq!(hash(&SDS_HEAD[20..length as usize]), stored);
    }

    #[test]
    fn secure_lists_three_descriptors() {
        let secure = secure();
        assert_eq!(&secure.sds[..SDS_HEAD.len()], SDS_HEAD);
        assert_eq!(&secure.sds[SDS_BLOCK..SDS_BLOCK + SDS_HEAD.len()], SDS_HEAD);
        let sii_entries = u32::from_le_bytes(secure.sii_root[0x14..0x18].try_into().unwrap()) - 0x10;
        // Drei Einträge zu je 0x28 Bytes und der Abschlusseintrag.
        assert_eq!(sii_entries, 3 * 0x28 + 0x10);
        let sdh_entries = u32::from_le_bytes(secure.sdh_root[0x14..0x18].try_into().unwrap()) - 0x10;
        assert_eq!(sdh_entries, 3 * 0x30 + 0x10);
    }

    #[test]
    fn user_descriptor_is_well_formed() {
        let sd = user_sd();
        let owner = u32::from_le_bytes(sd[4..8].try_into().unwrap()) as usize;
        assert_eq!(&sd[owner..owner + 16], &administrators()[..]);
        assert_eq!(sd.len() % 4, 0);
    }
}
