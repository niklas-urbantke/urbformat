// SPDX-License-Identifier: GPL-2.0-or-later
//
// Installs SYSLINUX on a FAT32 file system written by urbformat.
//
// Ported to Rust from libinstaller/syslxmod.c and libinstaller/setadv.c of
// SYSLINUX 6.04-pre1:
//
//   Copyright 1998-2008 H. Peter Anvin - All Rights Reserved
//   Copyright 2007-2008 H. Peter Anvin - All Rights Reserved
//   Copyright 2009-2014 Intel Corporation; author H. Peter Anvin
//
//   This program is free software; you can redistribute it and/or modify
//   it under the terms of the GNU General Public License as published by
//   the Free Software Foundation, Inc., 53 Temple Place Ste 330,
//   Boston MA 02111-1307, USA; either version 2 of the License, or
//   (at your option) any later version; incorporated herein by reference.
//
// Geändert 2026-12-19 für urbformat: nach Rust übertragen, nur der Teil für
// FAT32 ohne RAID-, Stupid- und Unterverzeichnis-Modus. Die Binärdateien
// liegen unverändert unter assets/syslinux/ (Herkunft in docs/THIRD_PARTY.md).
//
// Ablauf wie beim Original: ldlinux.sys zusammenhängend in die Wurzel
// schreiben, danach seine Sektorliste in den Bootsektor und den Kopf von
// ldlinux.sys eintragen. Der Bootsektor lädt damit ldlinux.sys, ohne das
// Dateisystem zu kennen.

use std::io::{Seek, Write};

use crate::filesystem::{ATTR_HIDDEN, ATTR_READ_ONLY, ATTR_SYSTEM, Fat32Writer, TreeWriter};
use crate::{Error, Result};

/// Version of the bundled SYSLINUX. ISOs whose ISOLINUX has the same major
/// version (6) work with it; their modules are loaded by our ldlinux.c32.
pub const VERSION: &str = "6.04-pre1";
pub const MAJOR_VERSION: u32 = 6;

const LDLINUX_SYS: &[u8] = include_bytes!("../assets/syslinux/ldlinux.sys");
const LDLINUX_BSS: &[u8; 512] = include_bytes!("../assets/syslinux/ldlinux.bss");
pub const LDLINUX_C32: &[u8] = include_bytes!("../assets/syslinux/ldlinux.c32");
/// MBR code for drives with an MBR partition table (440 bytes).
pub const MBR: &[u8; 440] = include_bytes!("../assets/syslinux/mbr.bin");
/// MBR code for GPT drives: boots the partition with the legacy BIOS bootable attribute.
pub const GPT_MBR: &[u8; 440] = include_bytes!("../assets/syslinux/gptmbr.bin");

const SECTOR: usize = 512;
const LDLINUX_MAGIC: u32 = 0x3eb2_02fe;
const ADV_SIZE: usize = 512;
const ADV_MAGIC1: u32 = 0x5a2d_2fa5;
const ADV_MAGIC2: u32 = 0xa304_1767;
const ADV_MAGIC3: u32 = 0xdd28_bf64;

/// Range of the FAT32 boot sector that belongs to the boot loader: jump and
/// OEM name, then everything after the BIOS parameter block.
const BOOT_HEAD: std::ops::Range<usize> = 0..11;
const BOOT_CODE: std::ops::Range<usize> = 90..510;

fn get16(data: &[u8], offset: usize) -> usize {
    u16::from_le_bytes([data[offset], data[offset + 1]]) as usize
}

fn get32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().expect("four bytes"))
}

fn put16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

/// ldlinux.sys padded to whole sectors (the original installer embeds it
/// the same way), without the two ADV sectors.
fn boot_image() -> Vec<u8> {
    let mut image = LDLINUX_SYS.to_vec();
    image.resize(LDLINUX_SYS.len().div_ceil(SECTOR) * SECTOR, 0);
    image
}

/// Size of ldlinux.sys on the file system: image plus two ADV sectors.
pub fn ldlinux_sys_size() -> u64 {
    (boot_image().len() + 2 * ADV_SIZE) as u64
}

/// Empty "auxiliary data vector", two identical copies (setadv.c).
fn empty_adv() -> [u8; 2 * ADV_SIZE] {
    let mut adv = [0u8; 2 * ADV_SIZE];
    put32(&mut adv, 0, ADV_MAGIC1);
    let mut checksum = ADV_MAGIC2;
    for offset in (8..ADV_SIZE - 4).step_by(4) {
        checksum = checksum.wrapping_sub(get32(&adv, offset));
    }
    put32(&mut adv, 4, checksum);
    put32(&mut adv, ADV_SIZE - 4, ADV_MAGIC3);
    let (first, second) = adv.split_at_mut(ADV_SIZE);
    second.copy_from_slice(first);
    adv
}

/// Sector extents as ldlinux.sys expects them: runs of consecutive sectors
/// below 64 KiB that do not cross a 64 KiB boundary in memory, where
/// ldlinux.sys is loaded from 0x8000 on.
fn extents(sectors: &[u64]) -> Vec<(u64, u16)> {
    let mut result = Vec::new();
    let mut address: u32 = 0x8000;
    let mut base = address;
    let (mut lba, mut len) = (0u64, 0u32);
    for &sector in sectors {
        if len > 0 {
            let bytes = (len + 1) * SECTOR as u32;
            if sector == lba + u64::from(len) && bytes < 65536 && ((address ^ (base + bytes - 1)) & 0xffff_0000) == 0 {
                len += 1;
                address += SECTOR as u32;
                continue;
            }
            result.push((lba, len as u16));
        }
        base = address;
        lba = sector;
        len = 1;
        address += SECTOR as u32;
    }
    if len > 0 {
        result.push((lba, len as u16));
    }
    result
}

/// The finished files and boot code for one installation.
pub struct Installation {
    /// Content of /ldlinux.sys, including the ADV sectors.
    pub ldlinux_sys: Vec<u8>,
    /// Boot sector whose `BOOT_HEAD` and `BOOT_CODE` ranges go into the FAT32
    /// boot sector (and its backup).
    pub boot_sector: [u8; 512],
}

/// Prepares ldlinux.sys and the boot sector for a file stored contiguously
/// from `first_sector` on, counted in 512-byte sectors from the start of the
/// file system (the boot code adds the partition offset itself).
pub fn install(first_sector: u64) -> Result<Installation> {
    let mut image = boot_image();
    let total_sectors = image.len() / SECTOR + 2;
    let sectors: Vec<u64> = (first_sector..first_sector + total_sectors as u64).collect();
    let mut boot_sector = *LDLINUX_BSS;

    // Den Patchbereich über seine Kennung suchen, wie das Original.
    let patch = (0..image.len() - 4)
        .step_by(4)
        .find(|&offset| get32(&image, offset) == LDLINUX_MAGIC)
        .ok_or_else(|| Error::Unsupported("ldlinux.sys has no patch area".into()))?;
    // struct patch_area: magic, instance, data_sectors, adv_sectors, dwords,
    // checksum, maxtransfer, epaoffset
    let epa = get16(&image, patch + 22);
    // struct ext_patch_area
    let adv_pointers = get16(&image, epa);
    let extent_offset = get16(&image, epa + 10);
    let extent_count = get16(&image, epa + 12);
    let sect1_low = get16(&image, epa + 14);
    let sect1_high = get16(&image, epa + 16);
    for offset in [sect1_low, sect1_high] {
        if !BOOT_CODE.contains(&offset) {
            return Err(Error::Unsupported("unexpected SYSLINUX boot sector layout".into()));
        }
    }

    // Der erste Sektor steht im Bootsektor, der Rest in ldlinux.sys selbst.
    put32(&mut boot_sector, sect1_low, sectors[0] as u32);
    put32(&mut boot_sector, sect1_high, (sectors[0] >> 32) as u32);
    let data_sectors = total_sectors - 2;
    let dwords = image.len() / 4;
    put16(&mut image, patch + 8, data_sectors as u16);
    put16(&mut image, patch + 10, 2);
    put32(&mut image, patch + 12, dwords as u32);

    let runs = extents(&sectors[1..data_sectors]);
    if runs.len() > extent_count {
        return Err(Error::Unsupported("ldlinux.sys has too little room for its sector list".into()));
    }
    image[extent_offset..extent_offset + extent_count * 10].fill(0);
    for (index, (lba, len)) in runs.into_iter().enumerate() {
        put64(&mut image, extent_offset + index * 10, lba);
        put16(&mut image, extent_offset + index * 10 + 8, len);
    }
    put64(&mut image, adv_pointers, sectors[data_sectors]);
    put64(&mut image, adv_pointers + 8, sectors[data_sectors + 1]);

    // Negative Prüfsumme über alle vollständigen Doppelwörter.
    put32(&mut image, patch + 16, 0);
    let mut checksum = LDLINUX_MAGIC;
    for index in 0..dwords {
        checksum = checksum.wrapping_sub(get32(&image, index * 4));
    }
    put32(&mut image, patch + 16, checksum);

    image.extend_from_slice(&empty_adv());
    Ok(Installation { ldlinux_sys: image, boot_sector })
}

/// Writes /ldlinux.sys and /ldlinux.c32 and sets the boot code. The MBR
/// (`MBR` or `GPT_MBR`) is part of the partition table and set there.
pub fn install_on<D: Write + Seek>(fs: &mut Fat32Writer<'_, D>) -> Result<()> {
    let size = ldlinux_sys_size();
    // Wie beim Original: erst Platz belegen, dann mit der eigenen Lage füllen.
    // Schreibgeschützt, versteckt und System, damit niemand die Datei verschiebt.
    let offset = fs.write_file_with_attributes(
        &["ldlinux.sys".to_string()],
        size,
        ATTR_READ_ONLY | ATTR_HIDDEN | ATTR_SYSTEM,
        &mut |out| Ok(std::io::copy(&mut std::io::Read::take(std::io::repeat(0), size), out).map(|_| ())?),
    )?;
    let installation = install(offset / SECTOR as u64)?;
    fs.rewrite(offset, &installation.ldlinux_sys)?;
    let sector = installation.boot_sector;
    fs.set_boot_record(vec![(BOOT_HEAD.start, sector[BOOT_HEAD].to_vec()), (BOOT_CODE.start, sector[BOOT_CODE].to_vec())])?;
    fs.write_file(&["ldlinux.c32".to_string()], LDLINUX_C32.len() as u64, &mut |out| Ok(out.write_all(LDLINUX_C32)?))
}

/// Configuration that hands over to an ISOLINUX configuration, as Rufus
/// does it: SYSLINUX does not look for isolinux.cfg by itself.
pub fn redirect_config(isolinux_dir: &str) -> String {
    let dir = isolinux_dir.trim_end_matches('/');
    format!("DEFAULT loadconfig\n\nLABEL loadconfig\n  CONFIG {dir}/isolinux.cfg\n  APPEND {dir}/\n")
}

/// Major version from the banner inside isolinux.bin, e.g. 6 for "ISOLINUX 6.04".
pub fn isolinux_major_version(isolinux_bin: &[u8]) -> Option<u32> {
    let marker = b"ISOLINUX ";
    let start = isolinux_bin.windows(marker.len()).position(|window| window == marker)? + marker.len();
    let digits: String = isolinux_bin[start..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_files_match_their_version() {
        assert!(LDLINUX_SYS.windows(13).any(|w| w == b"SYSLINUX 6.04"));
        assert_eq!(&LDLINUX_C32[1..4], b"ELF");
        assert_eq!(ldlinux_sys_size() % SECTOR as u64, 0);
    }

    #[test]
    fn patch_is_consistent() {
        let installation = install(1000).unwrap();
        let image = &installation.ldlinux_sys;
        let patch = (0..image.len()).step_by(4).find(|&o| get32(image, o) == LDLINUX_MAGIC).unwrap();
        let dwords = get32(image, patch + 12) as usize;
        // Prüfsumme: Summe aller Doppelwörter ergibt die Kennung.
        let sum = (0..dwords).fold(0u32, |sum, i| sum.wrapping_add(get32(image, i * 4)));
        assert_eq!(sum, LDLINUX_MAGIC);
        // Erster Sektor im Bootsektor.
        let epa = get16(image, patch + 22);
        assert_eq!(get32(&installation.boot_sector, get16(image, epa + 14)), 1000);
        // ADV: Kennungen am Ende der Datei.
        let adv = &image[image.len() - 2 * ADV_SIZE..];
        assert_eq!(get32(adv, 0), ADV_MAGIC1);
        assert_eq!(get32(adv, ADV_SIZE - 4), ADV_MAGIC3);
        assert_eq!(adv[..ADV_SIZE], adv[ADV_SIZE..]);
        assert_eq!(image.len() as u64, ldlinux_sys_size());
    }

    #[test]
    fn extents_respect_64k_limits() {
        let sectors: Vec<u64> = (100..400).collect();
        let runs = extents(&sectors);
        assert_eq!(runs.iter().map(|r| u64::from(r.1)).sum::<u64>(), 300);
        assert!(runs.iter().all(|&(_, len)| (len as usize) * SECTOR < 65536));
        // Lücke erzwingt einen neuen Abschnitt.
        assert_eq!(extents(&[5, 6, 9]), vec![(5, 2), (9, 1)]);
    }

    #[test]
    fn reads_isolinux_version_and_writes_redirect() {
        assert_eq!(isolinux_major_version(b"xxISOLINUX 6.04 6.04-pre3"), Some(6));
        assert_eq!(isolinux_major_version(b"ISOLINUX 4.07 "), Some(4));
        assert_eq!(isolinux_major_version(b"nothing"), None);
        assert!(redirect_config("/isolinux/").contains("CONFIG /isolinux/isolinux.cfg\n  APPEND /isolinux/\n"));
    }
}
