// SPDX-License-Identifier: GPL-3.0-or-later
//! Grub4DOS, the boot manager Rufus offers for BIOS PCs: its loader goes
//! into the MBR and the sectors behind it, and finds the file grldr on a
//! FAT32 or NTFS partition. Without a menu.lst next to it, Grub4DOS opens
//! its command line. Origin of the files: assets/grub4dos/readme.txt.

pub const VERSION: &str = "0.4.6a";

const GRLDR_MBR: &[u8; 8192] = include_bytes!("../assets/grub4dos/grldr.mbr");

/// Boot code for the MBR (without partition table).
pub const MBR: &[u8; 440] = GRLDR_MBR.first_chunk::<440>().expect("grldr.mbr has 8 KiB");

/// The rest of the loader, for the sectors behind the MBR.
pub const BOOT_SECTORS: &[u8] = GRLDR_MBR.split_at(512).1;

/// File name and content of the loader on the partition.
pub const GRLDR: (&str, &[u8]) = ("grldr", include_bytes!("../assets/grub4dos/grldr"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_fits_in_front_of_the_partition() {
        // Sektor 1 bis 15, weit vor dem Beginn der ersten Partition bei 1 MiB.
        assert_eq!(BOOT_SECTORS.len(), 15 * 512);
        assert_eq!(&GRLDR_MBR[510..512], &[0x55, 0xaa]);
        assert_eq!(&MBR[..2], &[0xeb, 0x5e]);
        // grldr beginnt mit einem Sprung wie ein Bootsektor.
        assert_eq!(GRLDR.1[0], 0xeb);
    }
}
