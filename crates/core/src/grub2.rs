// SPDX-License-Identifier: GPL-3.0-or-later
//! BIOS boot of ISOs that start via GRUB 2 (i386-pc), the way Rufus does it:
//! GRUB's boot.img goes into the MBR, a core.img right behind it (sector 1
//! onwards, in front of the first partition). core.img reads the first
//! partition and loads the other modules from the ISO's /boot/grub/i386-pc,
//! so its version has to match the GRUB of the ISO. urbformat brings the
//! versions listed in CORE_IMAGES; origin and checksums are in
//! assets/grub2/readme.txt.
//!
//! The core images are upstream builds. Distributions patch GRUB (Ubuntu
//! 24.04: "2.12-1ubuntu7.3"), and in QEMU the upstream 2.12 core.img resets
//! the PC as soon as it loads Ubuntu's normal.mod. Such builds are detected
//! by their package version and get no BIOS boot via GRUB.

/// Where an ISO keeps the BIOS modules of GRUB. Rufus also knows
/// /boot/grub2 (Fedora and others), which needs a core.img with another
/// prefix; urbformat does not bring one.
pub const MODULE_DIR: &str = "boot/grub/i386-pc";
/// GRUB's version string sits in normal.mod.
pub const NORMAL_MODULE: &str = "boot/grub/i386-pc/normal.mod";

const BOOT_IMAGE: &[u8; 512] = include_bytes!("../assets/grub2/boot.img");
/// boot.img without disk signature and partition table.
pub const MBR: &[u8; 440] = match BOOT_IMAGE.first_chunk::<440>() {
    Some(code) => code,
    None => panic!("boot.img is shorter than 440 bytes"),
};

const CORE_IMAGES: [(&str, &[u8]); 3] = [
    ("2.12", include_bytes!("../assets/grub2/core-2.12.img")),
    ("2.14", include_bytes!("../assets/grub2/core-2.14.img")),
    ("2.16", include_bytes!("../assets/grub2/core-2.16.img")),
];

/// Versions with a matching core.img, for messages.
pub fn supported_versions() -> Vec<&'static str> {
    CORE_IMAGES.iter().map(|(version, _)| *version).collect()
}

/// The core.img for this GRUB version, if urbformat has one.
pub fn core_image(version: &str) -> Option<&'static [u8]> {
    CORE_IMAGES.iter().find(|(known, _)| *known == version).map(|(_, image)| *image)
}

/// Reads the version from normal.mod: GRUB keeps the format string
/// "GNU GRUB  version %s" and, as next string, the version itself, as
/// Rufus' GetGrubVersion (src/iso.c) expects it.
pub fn version_from_module(module: &[u8]) -> Option<String> {
    const PATTERNS: [&[u8]; 2] = [b"GRUB  version %s\0", b"GRUB version %s\0"];
    for pattern in PATTERNS {
        if let Some(position) = module.windows(pattern.len()).position(|w| w == pattern) {
            let rest = &module[position + pattern.len()..];
            let end = rest.iter().position(|&b| b == 0)?;
            let version = std::str::from_utf8(&rest[..end]).ok()?.trim();
            // Rufus verwirft leere und mit 0 beginnende Angaben.
            if !version.is_empty() && !version.starts_with('0') {
                return Some(version.to_string());
            }
        }
    }
    None
}

/// The package version of a distribution build, e.g. "2.12-1ubuntu7.3":
/// Debian and Ubuntu keep it as separate string next to the plain version.
pub fn distribution_build(module: &[u8], version: &str) -> Option<String> {
    let prefix = format!("{version}-");
    module
        .split(|&b| b == 0)
        .filter_map(|text| std::str::from_utf8(text).ok())
        .find(|text| text.starts_with(&prefix) && text.len() > prefix.len() && text.len() < 64)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_like_rufus() {
        let module = b"\x7fELF...GNU GRUB  version %s\x002.12\x00Ubuntu";
        assert_eq!(version_from_module(module).as_deref(), Some("2.12"));
        assert_eq!(version_from_module(b"GRUB version %s\x002.16\x00").as_deref(), Some("2.16"));
        assert_eq!(version_from_module(b"GRUB  version %s\x00\x00"), None);
        assert_eq!(version_from_module(b"nothing"), None);
    }

    #[test]
    fn recognises_distribution_builds() {
        let ubuntu = b"GNU GRUB  version %s\x002.12\x00ESC\x00grub_platform\x002.12-1ubuntu7.3\x00package_version";
        assert_eq!(distribution_build(ubuntu, "2.12").as_deref(), Some("2.12-1ubuntu7.3"));
        assert_eq!(distribution_build(b"GNU GRUB  version %s\x002.16\x00ESC", "2.16"), None);
    }

    #[test]
    fn images_are_ready_for_sector_one() {
        // boot.img lädt den Kern ab Sektor 1, der Sprung bei 0x66 ist ausgenopt.
        assert_eq!(&MBR[0x5c..0x64], &[1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&MBR[0x66..0x68], &[0x90, 0x90]);
        for (version, image) in CORE_IMAGES {
            // Die Blockliste im ersten Sektor beginnt bei Sektor 2 und deckt den Rest ab.
            let start = u64::from_le_bytes(image[0x1f4..0x1fc].try_into().unwrap());
            let length = u16::from_le_bytes([image[0x1fc], image[0x1fd]]);
            assert_eq!(start, 2, "{version}");
            assert_eq!(usize::from(length) + 1, image.len().div_ceil(512), "{version}");
            assert!(image.len() < 1024 * 1024 - 512, "{version} must fit in front of the first partition");
        }
        assert_eq!(core_image("2.12").map(<[u8]>::len), Some(35918));
        assert!(core_image("2.06").is_none());
    }
}
