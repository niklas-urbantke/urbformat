// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks UEFI boot loaders against the Secure Boot revocation lists, like
//! Rufus does when an ISO is selected. A revoked loader is refused by every
//! PC with current Secure Boot updates, the stick then only starts with
//! Secure Boot switched off.
//!
//! Two lists are bundled (see docs/THIRD_PARTY.md):
//! - the DBX from Microsoft: SHA-256 Authenticode hashes of revoked binaries,
//! - the SBAT level from shim: minimum generations per component (grub, shim, ...).
//!
//! The hash computation follows the Authenticode specification ("Windows
//! Authenticode Portable Executable Signature Format"), as do u-boot and
//! Rufus (efi_image_parse in hash.c).

use std::collections::HashSet;

use sha2::{Digest, Sha256};

const DBX_X64: &[u8] = include_bytes!("../assets/secureboot/dbx_x64.efiauth2");
const DBX_IA32: &[u8] = include_bytes!("../assets/secureboot/dbx_ia32.efiauth2");
const DBX_AARCH64: &[u8] = include_bytes!("../assets/secureboot/dbx_aarch64.efiauth2");
const DBX_ARM: &[u8] = include_bytes!("../assets/secureboot/dbx_arm.efiauth2");
const SBAT_LEVELS: &str = include_str!("../assets/secureboot/SbatLevel_Variable.txt");

/// EFI_CERT_SHA256_GUID c1c41626-504c-4092-aca9-41f936934328, as stored on disk.
const CERT_SHA256: [u8; 16] = [0x26, 0x16, 0xc4, 0xc1, 0x4c, 0x50, 0x92, 0x40, 0xac, 0xa9, 0x41, 0xf9, 0x36, 0x93, 0x43, 0x28];

const MACHINE_I386: u16 = 0x014c;
const MACHINE_ARM: u16 = 0x01c2;
const MACHINE_ARMNT: u16 = 0x01c4;
const MACHINE_AMD64: u16 = 0x8664;
const MACHINE_ARM64: u16 = 0xaa64;

/// Why a boot loader will not start under Secure Boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revocation {
    /// Its hash is in the DBX.
    Dbx,
    /// A component is older than the SBAT level allows.
    Sbat { component: String, generation: u32, minimum: u32 },
}

impl std::fmt::Display for Revocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Revocation::Dbx => write!(f, "listed in the UEFI revocation database (DBX)"),
            Revocation::Sbat { component, generation, minimum } => {
                write!(f, "SBAT generation {generation} of {component} is below the required {minimum}")
            }
        }
    }
}

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(offset..offset + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?))
}

struct Section {
    name: [u8; 8],
    raw_size: usize,
    raw_offset: usize,
}

/// The parts of a PE header the checks need.
struct PeImage {
    machine: u16,
    checksum_offset: usize,
    /// Offset of the certificate table entry in the data directory, if present.
    security_entry: Option<usize>,
    header_size: usize,
    certificate_size: usize,
    sections: Vec<Section>,
}

impl PeImage {
    fn parse(data: &[u8]) -> Option<Self> {
        if data.get(..2)? != b"MZ" {
            return None;
        }
        let pe = u32_at(data, 0x3c)? as usize;
        if data.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let machine = u16_at(data, pe + 4)?;
        let section_count = u16_at(data, pe + 6)? as usize;
        let optional_size = u16_at(data, pe + 20)? as usize;
        let optional = pe + 24;
        let (rva_count_offset, directory) = match u16_at(data, optional)? {
            0x10b => (optional + 92, optional + 96),
            0x20b => (optional + 108, optional + 112),
            _ => return None,
        };
        let header_size = u32_at(data, optional + 60)? as usize;
        let security_entry = (u32_at(data, rva_count_offset)? > 4).then_some(directory + 4 * 8);
        let certificate_size = match security_entry {
            Some(entry) => u32_at(data, entry + 4)? as usize,
            None => 0,
        };
        let table = optional + optional_size;
        let mut sections = Vec::with_capacity(section_count);
        for index in 0..section_count {
            let header = data.get(table + index * 40..table + (index + 1) * 40)?;
            sections.push(Section {
                name: header[..8].try_into().ok()?,
                raw_size: u32_at(header, 16)? as usize,
                raw_offset: u32_at(header, 20)? as usize,
            });
        }
        if header_size > data.len() || certificate_size > data.len() {
            return None;
        }
        Some(PeImage { machine, checksum_offset: optional + 64, security_entry, header_size, certificate_size, sections })
    }

    fn section<'a>(&self, data: &'a [u8], name: &str) -> Option<&'a [u8]> {
        let section = self.sections.iter().find(|s| s.name.split(|b| *b == 0).next() == Some(name.as_bytes()))?;
        data.get(section.raw_offset..section.raw_offset + section.raw_size)
    }

    /// SHA-256 over the image without checksum, certificate table entry and
    /// the certificates themselves.
    fn authenticode_sha256(&self, data: &[u8]) -> Option<[u8; 32]> {
        let mut hasher = Sha256::new();
        hasher.update(data.get(..self.checksum_offset)?);
        match self.security_entry {
            Some(entry) => {
                hasher.update(data.get(self.checksum_offset + 4..entry)?);
                hasher.update(data.get(entry + 8..self.header_size)?);
            }
            None => hasher.update(data.get(self.checksum_offset + 4..self.header_size)?),
        }
        let mut sections: Vec<&Section> = self.sections.iter().filter(|s| s.raw_size > 0).collect();
        sections.sort_by_key(|s| s.raw_offset);
        let mut hashed = self.header_size;
        for section in sections {
            hasher.update(data.get(section.raw_offset..section.raw_offset + section.raw_size)?);
            hashed += section.raw_size;
        }
        // Daten hinter den Abschnitten zählen mit, nur die Zertifikate am Ende nicht.
        let end = data.len().checked_sub(self.certificate_size)?;
        if hashed < end {
            hasher.update(&data[hashed..end]);
        }
        Some(hasher.finalize().into())
    }
}

/// Authenticode SHA-256 of a PE file, `None` if it is no valid PE file.
pub fn authenticode_sha256(data: &[u8]) -> Option<[u8; 32]> {
    PeImage::parse(data)?.authenticode_sha256(data)
}

/// SHA-256 hashes from a DBX update (EFI_VARIABLE_AUTHENTICATION_2 followed
/// by EFI_SIGNATURE_LISTs). Lists of other types (certificates) are skipped.
pub fn dbx_hashes(update: &[u8]) -> HashSet<[u8; 32]> {
    let mut hashes = HashSet::new();
    // EFI_TIME (16 Bytes), dann WIN_CERTIFICATE_UEFI_GUID mit eigener Länge.
    let Some(auth_length) = u32_at(update, 16) else { return hashes };
    let mut offset = 16 + auth_length as usize;
    while let (Some(kind), Some(list_size), Some(header_size), Some(entry_size)) = (
        update.get(offset..offset + 16),
        u32_at(update, offset + 16),
        u32_at(update, offset + 20),
        u32_at(update, offset + 24),
    ) {
        let (list_size, header_size, entry_size) = (list_size as usize, header_size as usize, entry_size as usize);
        if list_size < 28 + header_size || offset + list_size > update.len() {
            break;
        }
        // Jeder Eintrag: Besitzer-GUID (16 Bytes), dann der Hash.
        if kind == CERT_SHA256 && entry_size == 16 + 32 {
            let entries = &update[offset + 28 + header_size..offset + list_size];
            hashes.extend(entries.chunks_exact(entry_size).map(|entry| <[u8; 32]>::try_from(&entry[16..]).unwrap()));
        }
        offset += list_size;
    }
    hashes
}

fn dbx_for(machine: u16) -> Option<&'static [u8]> {
    match machine {
        MACHINE_AMD64 => Some(DBX_X64),
        MACHINE_I386 => Some(DBX_IA32),
        MACHINE_ARM64 => Some(DBX_AARCH64),
        MACHINE_ARM | MACHINE_ARMNT => Some(DBX_ARM),
        _ => None,
    }
}

/// The newest SBAT level from shim's SbatLevel_Variable.txt: the last block
/// that starts with "sbat,1,", as (component, minimum generation).
pub fn sbat_level(text: &str) -> Vec<(String, u32)> {
    let Some(start) = text.rfind("\nsbat,1,") else { return Vec::new() };
    text[start + 1..]
        .lines()
        .skip(1)
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| {
            let mut fields = line.split(',');
            Some((fields.next()?.trim().to_string(), fields.next()?.trim().parse().ok()?))
        })
        .collect()
}

/// Entries of a .sbat section as (component, generation).
fn sbat_entries(section: &[u8]) -> Vec<(String, u32)> {
    let text = section.split(|b| *b == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(',');
            Some((fields.next()?.trim().to_string(), fields.next()?.trim().parse().ok()?))
        })
        .collect()
}

fn check_sbat(entries: &[(String, u32)], level: &[(String, u32)]) -> Option<Revocation> {
    entries.iter().find_map(|(component, generation)| {
        let (_, minimum) = level.iter().find(|(name, _)| name == component)?;
        (generation < minimum).then(|| Revocation::Sbat { component: component.clone(), generation: *generation, minimum: *minimum })
    })
}

/// Checks one EFI binary against the bundled lists. `None` if it is not
/// revoked or no PE file at all.
pub fn check(data: &[u8]) -> Option<Revocation> {
    let image = PeImage::parse(data)?;
    if let (Some(dbx), Some(hash)) = (dbx_for(image.machine), image.authenticode_sha256(data))
        && dbx_hashes(dbx).contains(&hash)
    {
        return Some(Revocation::Dbx);
    }
    let section = image.section(data, ".sbat")?;
    check_sbat(&sbat_entries(section), &sbat_level(SBAT_LEVELS))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimales PE32+ mit einem Abschnitt ".sbat" und angehängter Zertifikatstabelle.
    fn sample_pe(sbat: &[u8], certificate: &[u8]) -> Vec<u8> {
        let mut data = vec![0u8; 0x400];
        data[..2].copy_from_slice(b"MZ");
        data[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        data[0x80..0x84].copy_from_slice(b"PE\0\0");
        data[0x84..0x86].copy_from_slice(&MACHINE_AMD64.to_le_bytes());
        data[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        data[0x94..0x96].copy_from_slice(&240u16.to_le_bytes());
        let optional = 0x98;
        data[optional..optional + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        data[optional + 60..optional + 64].copy_from_slice(&0x200u32.to_le_bytes());
        data[optional + 108..optional + 112].copy_from_slice(&16u32.to_le_bytes());
        let section = optional + 240;
        data[section..section + 5].copy_from_slice(b".sbat");
        data[section + 16..section + 20].copy_from_slice(&0x200u32.to_le_bytes());
        data[section + 20..section + 24].copy_from_slice(&0x200u32.to_le_bytes());
        data[0x200..0x200 + sbat.len()].copy_from_slice(sbat);
        let entry = optional + 112 + 32;
        data[entry..entry + 4].copy_from_slice(&0x400u32.to_le_bytes());
        data[entry + 4..entry + 8].copy_from_slice(&(certificate.len() as u32).to_le_bytes());
        data.extend_from_slice(certificate);
        data
    }

    #[test]
    fn hash_ignores_checksum_and_certificates() {
        let base = sample_pe(b"sbat,1,x\n", b"signature A");
        let hash = authenticode_sha256(&base).unwrap();
        let mut other = sample_pe(b"sbat,1,x\n", b"other signature");
        assert_eq!(authenticode_sha256(&other).unwrap(), hash);
        other[0x98 + 64] ^= 0xff;
        assert_eq!(authenticode_sha256(&other).unwrap(), hash, "checksum must not count");
        other[0x200] ^= 0xff;
        assert_ne!(authenticode_sha256(&other).unwrap(), hash);
        assert!(authenticode_sha256(b"not a PE file").is_none());
    }

    #[test]
    fn reads_bundled_dbx() {
        let hashes = dbx_hashes(DBX_X64);
        assert!(hashes.len() > 200, "{} hashes", hashes.len());
        assert!(!dbx_hashes(DBX_AARCH64).is_empty());
    }

    #[test]
    fn takes_newest_sbat_level() {
        let level = sbat_level(SBAT_LEVELS);
        let grub = level.iter().find(|(name, _)| name == "grub").unwrap().1;
        assert!(grub >= 7, "grub level {grub}");
        assert!(level.iter().any(|(name, _)| name == "shim"));
        assert!(level.iter().all(|(name, _)| name != "sbat"));
    }

    #[test]
    fn detects_old_grub_via_sbat() {
        let old = sample_pe(b"sbat,1,SBAT Version,sbat,1,https://github.com/rhboot/shim/blob/main/SBAT.md\ngrub,3,Free Software Foundation,grub,2.06,https://www.gnu.org/software/grub/\n\0", b"x");
        assert!(matches!(check(&old), Some(Revocation::Sbat { component, generation: 3, .. }) if component == "grub"));
        let current = sample_pe(b"sbat,1,SBAT Version,sbat,1,x\ngrub,99,Free Software Foundation,grub,2.14,x\n\0", b"x");
        assert_eq!(check(&current), None);
    }
}
