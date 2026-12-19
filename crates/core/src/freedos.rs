// SPDX-License-Identifier: GPL-3.0-or-later
//! FreeDOS on a FAT32 file system, as Rufus offers it for BIOS updates and
//! firmware tools.
//!
//! The FreeDOS files come from FreeDOS 1.4 by way of Rufus, the FAT32 boot
//! record from ms-sys (see docs/THIRD_PARTY.md). The boot record searches
//! KERNEL.SYS in the root directory by itself, so unlike SYSLINUX nothing
//! needs to know where the file ends up.

use std::io::{Seek, Write};

use crate::filesystem::{Fat32Writer, TreeWriter};
use crate::Result;

const BOOT_0X000: &[u8] = include_bytes!("../assets/freedos/boot_0x000.bin");
const BOOT_0X052: &[u8] = include_bytes!("../assets/freedos/boot_0x052.bin");
const BOOT_0X3F0: &[u8] = include_bytes!("../assets/freedos/boot_0x3f0.bin");

const ROOT_FILES: [(&str, &[u8]); 2] = [
    ("KERNEL.SYS", include_bytes!("../assets/freedos/KERNEL.SYS")),
    ("COMMAND.COM", include_bytes!("../assets/freedos/COMMAND.COM")),
];

/// Keyboard and code page support, in \LOCALE like at Rufus.
const LOCALE_FILES: [(&str, &[u8]); 5] = [
    ("DISPLAY.EXE", include_bytes!("../assets/freedos/DISPLAY.EXE")),
    ("KEYB.EXE", include_bytes!("../assets/freedos/KEYB.EXE")),
    ("KEYBOARD.SYS", include_bytes!("../assets/freedos/KEYBOARD.SYS")),
    ("MODE.COM", include_bytes!("../assets/freedos/MODE.COM")),
    ("EGA.CPX", include_bytes!("../assets/freedos/EGA.CPX")),
];

/// Layouts from KEYBOARD.SYS, by language code. All use code page 858
/// (Latin-1 with euro sign) from EGA.CPX.
const KEYBOARD_LAYOUTS: [(&str, &str); 9] =
    [("de", "de"), ("fr", "fr"), ("es", "es"), ("nl", "nl"), ("en-gb", "uk"), ("da", "dk"), ("nb", "no"), ("fi", "fi"), ("pt-br", "br")];

/// FreeDOS layout for a language such as "de" or "de-AT"; `None` means the
/// US layout built into the BIOS.
pub fn keyboard_layout(language: &str) -> Option<&'static str> {
    let language = language.to_ascii_lowercase().replace('_', "-");
    KEYBOARD_LAYOUTS
        .iter()
        .find(|(code, _)| language == *code)
        .or_else(|| KEYBOARD_LAYOUTS.iter().find(|(code, _)| language.split('-').next() == Some(code)))
        .map(|(_, layout)| *layout)
}

fn autoexec(layout: Option<&str>) -> String {
    let mut text = String::from("@ECHO OFF\r\nSET PATH=\\;\\LOCALE\r\nSET DOSDIR=\\\r\n");
    if let Some(layout) = layout {
        text.push_str("DISPLAY CON=(EGA,,1)\r\n");
        text.push_str("MODE CON CODEPAGE PREPARE=((858) \\LOCALE\\EGA.CPX)\r\n");
        text.push_str("MODE CON CODEPAGE SELECT=858\r\n");
        text.push_str(&format!("KEYB {},858,\\LOCALE\\KEYBOARD.SYS\r\n", layout.to_ascii_uppercase()));
    }
    text
}

fn config_sys() -> &'static str {
    "FILES=40\r\nBUFFERS=20\r\nLASTDRIVE=Z\r\nSHELL=\\COMMAND.COM \\ /E:1024 /P=\\AUTOEXEC.BAT\r\n"
}

fn write_text<D: Write + Seek>(fs: &mut Fat32Writer<'_, D>, path: &[&str], data: &[u8]) -> Result<()> {
    let path: Vec<String> = path.iter().map(|part| part.to_string()).collect();
    fs.write_file(&path, data.len() as u64, &mut |out| Ok(out.write_all(data)?))
}

/// Writes FreeDOS onto the file system and sets its boot record. The MBR
/// must boot the active partition (e.g. `syslinux::MBR`).
pub fn install_on<D: Write + Seek>(fs: &mut Fat32Writer<'_, D>, keyboard: Option<&str>) -> Result<()> {
    for (name, data) in ROOT_FILES {
        write_text(fs, &[name], data)?;
    }
    fs.create_dir(&["LOCALE".to_string()])?;
    for (name, data) in LOCALE_FILES {
        write_text(fs, &["LOCALE", name], data)?;
    }
    write_text(fs, &["CONFIG.SYS"], config_sys().as_bytes())?;
    write_text(fs, &["AUTOEXEC.BAT"], autoexec(keyboard).as_bytes())?;
    // Sprung und OEM-Name, Code hinter dem Parameterblock bis vor die
    // freien Cluster im FSInfo-Sektor, dann FSInfo-Ende und dritter Sektor.
    fs.set_boot_record(vec![(0, BOOT_0X000.to_vec()), (0x52, BOOT_0X052.to_vec()), (0x3f0, BOOT_0X3F0.to_vec())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_keyboard_layouts() {
        assert_eq!(keyboard_layout("de-DE"), Some("de"));
        assert_eq!(keyboard_layout("de_AT"), Some("de"));
        assert_eq!(keyboard_layout("en-GB"), Some("uk"));
        assert_eq!(keyboard_layout("en-US"), None);
        assert_eq!(keyboard_layout("pt-BR"), Some("br"));
    }

    #[test]
    fn boot_record_keeps_fs_info_signatures() {
        // Die Teile überschreiben die Signaturen des FSInfo-Sektors mit denselben Werten.
        assert_eq!(&BOOT_0X052[0x200 - 0x52..0x204 - 0x52], b"RRaA");
        assert_eq!(&BOOT_0X052[0x3e4 - 0x52..0x3e8 - 0x52], b"rrAa");
        assert_eq!(0x52 + BOOT_0X052.len(), 0x3e8);
        assert_eq!(&BOOT_0X3F0[14..16], &[0x55, 0xaa]);
        assert!(BOOT_0X052.windows(16).any(|w| w == b"Loading FreeDOS "));
    }

    #[test]
    fn autoexec_sets_keyboard() {
        assert!(autoexec(Some("de")).contains("KEYB DE,858,\\LOCALE\\KEYBOARD.SYS\r\n"));
        assert!(!autoexec(None).contains("KEYB"));
    }
}
