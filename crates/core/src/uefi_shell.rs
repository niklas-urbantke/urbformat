// SPDX-License-Identifier: GPL-3.0-or-later
//! UEFI shell sticks: the shell of edk2 as default boot file on FAT32, so
//! that every UEFI PC starts it without further setup. Useful for firmware
//! updates, looking at disks and the boot configuration. The binaries come
//! from the UEFI-Shell project, see assets/uefi-shell/readme.txt.

use std::io::{Seek, Write};

use crate::Result;
use crate::filesystem::{Fat32Writer, TreeWriter};

/// Shell version, shown in the user interfaces.
pub const VERSION: &str = "2.2 (edk2-stable202608)";

/// Default boot paths per CPU architecture as the UEFI specification names
/// them, with the matching shell.
pub const BOOT_FILES: [(&str, &[u8]); 3] = [
    ("BOOTX64.EFI", include_bytes!("../assets/uefi-shell/shellx64.efi")),
    ("BOOTAA64.EFI", include_bytes!("../assets/uefi-shell/shellaa64.efi")),
    ("BOOTIA32.EFI", include_bytes!("../assets/uefi-shell/shellia32.efi")),
];

/// Writes the shells to /EFI/BOOT.
pub fn install_on<D: Write + Seek>(fs: &mut Fat32Writer<'_, D>) -> Result<()> {
    fs.create_dir(&["EFI".to_string()])?;
    fs.create_dir(&["EFI".to_string(), "BOOT".to_string()])?;
    for (name, data) in BOOT_FILES {
        let path = ["EFI".to_string(), "BOOT".to_string(), name.to_string()];
        fs.write_file(&path, data.len() as u64, &mut |out| Ok(out.write_all(data)?))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles_one_shell_per_architecture() {
        // PE-Kopf und Maschinentyp: x64 0x8664, AArch64 0xaa64, IA32 0x14c.
        for ((_, data), machine) in BOOT_FILES.iter().zip([0x8664u16, 0xaa64, 0x14c]) {
            assert_eq!(&data[..2], b"MZ");
            let pe = u32::from_le_bytes(data[0x3c..0x40].try_into().unwrap()) as usize;
            assert_eq!(&data[pe..pe + 4], b"PE\0\0");
            assert_eq!(u16::from_le_bytes([data[pe + 4], data[pe + 5]]), machine);
        }
    }
}
