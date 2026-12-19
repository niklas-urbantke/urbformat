// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows installation sticks: NTFS, so that install.wim larger than 4 GB
//! needs no splitting. BIOS boots through the NTFS boot code, which loads
//! BOOTMGR. UEFI boots through UEFI:NTFS on a small FAT partition behind
//! the NTFS partition: it loads an NTFS driver and starts the Windows boot
//! loader from the NTFS partition, with Secure Boot as well.

pub mod unattend;

use crate::Result;
use crate::filesystem::NtfsWriter;
use crate::iso9660::Tree;
use unattend::Architecture;

/// NTFS boot code from ms-sys, see docs/THIRD_PARTY.md. It sits behind the
/// BIOS parameter block, the jump in front of it is already in place.
const NTFS_BOOT_CODE: &[u8] = include_bytes!("../../assets/ntfs/boot_0x054.bin");
const NTFS_BOOT_CODE_OFFSET: usize = 0x54;

/// FAT partition with UEFI:NTFS by Pete Batard, see docs/THIRD_PARTY.md.
pub const UEFI_NTFS_IMAGE: &[u8] = include_bytes!("../../assets/uefi-ntfs/uefi-ntfs.img");
pub const UEFI_NTFS_LABEL: &str = "UEFI_NTFS";

/// Files whose presence marks a Windows installation medium (Vista and later).
const SETUP_IMAGES: [&str; 3] = ["sources/install.wim", "sources/install.esd", "sources/install.swm"];

/// What a Windows ISO brings for booting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsMedium {
    /// BOOTMGR in the root directory, needed for BIOS boot.
    pub bios: bool,
    /// EFI boot loader, needed for UEFI boot.
    pub uefi: bool,
}

/// Recognizes Windows installation ISOs by their setup image and boot.wim.
pub fn detect(tree: &Tree) -> Option<WindowsMedium> {
    let has_setup = SETUP_IMAGES.iter().any(|path| tree.find(path).is_some()) && tree.find("sources/boot.wim").is_some();
    has_setup.then(|| WindowsMedium {
        bios: tree.find("bootmgr").is_some(),
        uefi: tree.find("efi/boot/bootx64.efi").is_some() || tree.find("efi/boot/bootaa64.efi").is_some(),
    })
}

/// Architecture of the Windows on the medium, from its UEFI boot loader.
pub fn architecture(tree: &Tree) -> Option<Architecture> {
    [("efi/boot/bootx64.efi", Architecture::Amd64), ("efi/boot/bootaa64.efi", Architecture::Arm64), ("efi/boot/bootia32.efi", Architecture::X86)]
        .into_iter()
        .find(|(path, _)| tree.find(path).is_some())
        .map(|(_, architecture)| architecture)
}

/// Puts the boot code that loads BOOTMGR into $Boot.
pub fn install_boot_code<D: std::io::Write + std::io::Seek>(volume: &mut NtfsWriter<'_, D>) -> Result<()> {
    volume.set_boot_record(vec![(NTFS_BOOT_CODE_OFFSET, NTFS_BOOT_CODE.to_vec())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iso9660::Entry;

    fn tree(paths: &[&str]) -> Tree {
        let entries = paths.iter().map(|p| Entry::for_test(p, false, 1)).collect();
        Tree { entries, skipped_symlinks: Vec::new() }
    }

    #[test]
    fn detects_windows_media() {
        let windows = tree(&["bootmgr", "sources/boot.wim", "sources/install.wim", "efi/boot/bootx64.efi"]);
        assert_eq!(detect(&windows), Some(WindowsMedium { bios: true, uefi: true }));
        let arm = tree(&["sources/boot.wim", "sources/install.esd", "efi/boot/bootaa64.efi"]);
        assert_eq!(detect(&arm), Some(WindowsMedium { bios: false, uefi: true }));
        assert_eq!(detect(&tree(&["casper/vmlinuz", "efi/boot/bootx64.efi"])), None);
        assert_eq!(architecture(&windows), Some(Architecture::Amd64));
        assert_eq!(architecture(&arm), Some(Architecture::Arm64));
    }

    #[test]
    fn boot_code_ends_with_signature() {
        let end = NTFS_BOOT_CODE_OFFSET + NTFS_BOOT_CODE.len();
        assert!(end <= 8192);
        assert_eq!(&NTFS_BOOT_CODE[0x1fe - NTFS_BOOT_CODE_OFFSET..0x200 - NTFS_BOOT_CODE_OFFSET], &[0x55, 0xaa]);
    }

    #[test]
    fn uefi_ntfs_image_is_a_fat_volume_with_loaders() {
        assert_eq!(UEFI_NTFS_IMAGE.len(), 1 << 20);
        assert_eq!(&UEFI_NTFS_IMAGE[0x2b..0x36], b"UEFI_NTFS  ");
        assert_eq!(&UEFI_NTFS_IMAGE[510..512], &[0x55, 0xaa]);
    }
}
