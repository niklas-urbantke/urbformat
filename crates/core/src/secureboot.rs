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
//! Windows boot managers also carry a security version number (SVN) as a
//! resource; PCs with the mitigations against BlackLotus refuse older ones.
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

/// Minimum SVN of the Windows boot manager (major in the upper 16 bits), as
/// Rufus checks it (src/db.h, entry BOOTMGRSECURITYVERSIONNUMBER, 2025-05-10).
const BOOTMGR_MIN_SVN: u32 = 0xB_0000;
/// Name of the resource that holds the SVN of the Windows boot manager.
const SVN_RESOURCE: &str = "BOOTMGRSECURITYVERSIONNUMBER";
/// Resource directories nest three levels deep (type, name, language).
const MAX_RESOURCE_DEPTH: usize = 4;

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
    /// The security version of the Windows boot manager is too old.
    Svn { version: u32, minimum: u32 },
}

impl std::fmt::Display for Revocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Revocation::Dbx => write!(f, "listed in the UEFI revocation database (DBX)"),
            Revocation::Sbat { component, generation, minimum } => {
                write!(f, "SBAT generation {generation} of {component} is below the required {minimum}")
            }
            Revocation::Svn { version, minimum } => write!(
                f,
                "security version {}.{} of the Windows boot manager is below the required {}.{}",
                version >> 16,
                version & 0xffff,
                minimum >> 16,
                minimum & 0xffff
            ),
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
    virtual_size: usize,
    virtual_address: usize,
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
    /// RVA of the resource directory, 0 without resources.
    resources: usize,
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
        let directories = u32_at(data, rva_count_offset)?;
        let security_entry = (directories > 4).then_some(directory + 4 * 8);
        let resources = if directories > 2 { u32_at(data, directory + 2 * 8)? as usize } else { 0 };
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
                virtual_size: u32_at(header, 8)? as usize,
                virtual_address: u32_at(header, 12)? as usize,
                raw_size: u32_at(header, 16)? as usize,
                raw_offset: u32_at(header, 20)? as usize,
            });
        }
        if header_size > data.len() || certificate_size > data.len() {
            return None;
        }
        Some(PeImage { machine, checksum_offset: optional + 64, security_entry, header_size, certificate_size, resources, sections })
    }

    /// File offset of a relative virtual address.
    fn offset(&self, rva: usize) -> Option<usize> {
        let section = self
            .sections
            .iter()
            .find(|s| rva >= s.virtual_address && rva < s.virtual_address + s.virtual_size.max(s.raw_size))?;
        Some(section.raw_offset + (rva - section.virtual_address))
    }

    /// Data of the resource with this name, at any level of the resource tree.
    fn resource<'a>(&self, data: &'a [u8], name: &str) -> Option<&'a [u8]> {
        let root = self.offset(self.resources).filter(|_| self.resources != 0)?;
        let wanted: Vec<u16> = name.encode_utf16().collect();
        let (rva, size) = find_resource(data, root, 0, &wanted, MAX_RESOURCE_DEPTH)?;
        let start = self.offset(rva)?;
        data.get(start..start + size)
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

/// Bit that marks names and subdirectories in resource directory entries.
const RESOURCE_FLAG: u32 = 0x8000_0000;

/// Searches a resource directory (offsets relative to its root) for an entry
/// with this name and returns RVA and size of the first data below it.
fn find_resource(data: &[u8], root: usize, directory: usize, name: &[u16], depth: usize) -> Option<(usize, usize)> {
    if depth == 0 {
        return None;
    }
    let base = root + directory;
    let count = usize::from(u16_at(data, base + 12)?) + usize::from(u16_at(data, base + 14)?);
    for index in 0..count {
        let entry = base + 16 + index * 8;
        let id = u32_at(data, entry)?;
        let target = u32_at(data, entry + 4)?;
        let matches = id & RESOURCE_FLAG != 0 && {
            let string = root + (id & !RESOURCE_FLAG) as usize;
            let length = usize::from(u16_at(data, string)?);
            (0..length).map(|i| u16_at(data, string + 2 + 2 * i)).collect::<Option<Vec<u16>>>()? == name
        };
        let subdirectory = (target & RESOURCE_FLAG != 0).then_some((target & !RESOURCE_FLAG) as usize);
        let found = match (matches, subdirectory) {
            (true, Some(sub)) => first_resource(data, root, sub, depth - 1),
            (true, None) => resource_data(data, root + target as usize),
            (false, Some(sub)) => find_resource(data, root, sub, name, depth - 1),
            (false, None) => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn first_resource(data: &[u8], root: usize, directory: usize, depth: usize) -> Option<(usize, usize)> {
    if depth == 0 {
        return None;
    }
    let base = root + directory;
    let count = usize::from(u16_at(data, base + 12)?) + usize::from(u16_at(data, base + 14)?);
    (0..count).find_map(|index| {
        let target = u32_at(data, base + 16 + index * 8 + 4)?;
        if target & RESOURCE_FLAG != 0 {
            first_resource(data, root, (target & !RESOURCE_FLAG) as usize, depth - 1)
        } else {
            resource_data(data, root + target as usize)
        }
    })
}

/// IMAGE_RESOURCE_DATA_ENTRY: RVA and size of the data.
fn resource_data(data: &[u8], entry: usize) -> Option<(usize, usize)> {
    Some((u32_at(data, entry)? as usize, u32_at(data, entry + 4)? as usize))
}

/// Security version of a Windows boot manager, `None` for other binaries.
fn boot_manager_svn(image: &PeImage, data: &[u8]) -> Option<u32> {
    let value = image.resource(data, SVN_RESOURCE)?;
    // Rufus erwartet genau einen 32-Bit-Wert, alles andere wird ignoriert.
    if value.len() == 4 { u32_at(value, 0) } else { None }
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
    if let Some(section) = image.section(data, ".sbat")
        && let Some(revocation) = check_sbat(&sbat_entries(section), &sbat_level(SBAT_LEVELS))
    {
        return Some(revocation);
    }
    let version = boot_manager_svn(&image, data)?;
    (version < BOOTMGR_MIN_SVN).then_some(Revocation::Svn { version, minimum: BOOTMGR_MIN_SVN })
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

    /// PE mit einer Ressourcen-Hierarchie wie im Windows-Bootmanager: Name, Sprache, Daten.
    fn pe_with_svn(svn: u32) -> Vec<u8> {
        let mut tree = vec![0u8; 0x100];
        let named = |tree: &mut Vec<u8>, at: usize| tree[at + 12..at + 14].copy_from_slice(&1u16.to_le_bytes());
        // Wurzel: ein benannter Eintrag, der auf ein Unterverzeichnis zeigt.
        named(&mut tree, 0);
        tree[16..20].copy_from_slice(&(RESOURCE_FLAG | 0x40).to_le_bytes());
        tree[20..24].copy_from_slice(&(RESOURCE_FLAG | 0x20).to_le_bytes());
        // Unterverzeichnis mit einem Eintrag per Nummer (Sprache), der auf die Daten zeigt.
        tree[0x20 + 14..0x20 + 16].copy_from_slice(&1u16.to_le_bytes());
        tree[0x30..0x34].copy_from_slice(&0x409u32.to_le_bytes());
        tree[0x34..0x38].copy_from_slice(&0x80u32.to_le_bytes());
        let name: Vec<u16> = SVN_RESOURCE.encode_utf16().collect();
        tree[0x40..0x42].copy_from_slice(&(name.len() as u16).to_le_bytes());
        for (i, unit) in name.iter().enumerate() {
            tree[0x42 + 2 * i..0x44 + 2 * i].copy_from_slice(&unit.to_le_bytes());
        }
        tree[0x80..0x84].copy_from_slice(&(0x1000u32 + 0xa0).to_le_bytes());
        tree[0x84..0x88].copy_from_slice(&4u32.to_le_bytes());
        tree[0xa0..0xa4].copy_from_slice(&svn.to_le_bytes());
        let mut data = sample_pe(&tree, b"sig");
        let optional = 0x98;
        let section = optional + 240;
        data[section..section + 8].copy_from_slice(b".rsrc\0\0\0");
        data[section + 8..section + 12].copy_from_slice(&0x100u32.to_le_bytes());
        data[section + 12..section + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        data[optional + 112 + 16..optional + 112 + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        data
    }

    #[test]
    fn checks_windows_boot_manager_svn() {
        let old = pe_with_svn(0x7_0000);
        assert_eq!(check(&old), Some(Revocation::Svn { version: 0x7_0000, minimum: BOOTMGR_MIN_SVN }));
        assert_eq!(check(&pe_with_svn(BOOTMGR_MIN_SVN)), None);
        assert!(check(&old).unwrap().to_string().contains("7.0"));
    }
}
