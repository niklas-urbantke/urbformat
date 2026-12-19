// SPDX-License-Identifier: GPL-3.0-or-later
//! Tiny x86 real mode programs for boot sectors that cannot boot anything
//! themselves. Instead of hanging silently, the PC shows why.

pub const UEFI_ONLY_DRIVE: &str = "This drive only boots in UEFI mode. Please switch off CSM/legacy boot.";
pub const NOT_BOOTABLE_PARTITION: &str = "This partition is not bootable.";
pub const NOT_BOOTABLE_DRIVE: &str = "This drive is not bootable. Please remove it and restart.";

/// Prints `message` via the BIOS and halts. `origin` is the offset of the
/// code inside the sector, which the BIOS loads to 0x7c00.
pub fn bios_message(origin: u16, message: &str) -> Vec<u8> {
    const CODE_LENGTH: u16 = 25;
    let address = 0x7c00 + origin + CODE_LENGTH;
    let [low, high] = address.to_le_bytes();
    let mut code = vec![
        0xfa, // cli
        0x31, 0xc0, // xor ax, ax
        0x8e, 0xd8, // mov ds, ax
        0xbe, low, high, // mov si, message
        0xac, // next: lodsb
        0x08, 0xc0, // or al, al
        0x74, 0x09, // jz halt
        0xb4, 0x0e, // mov ah, 0x0e (Teletype-Ausgabe)
        0xbb, 0x07, 0x00, // mov bx, 7
        0xcd, 0x10, // int 0x10
        0xeb, 0xf2, // jmp next
        0xf4, // halt: hlt
        0xeb, 0xfd, // jmp halt
    ];
    debug_assert_eq!(code.len(), usize::from(CODE_LENGTH));
    code.extend_from_slice(b"\r\n");
    code.extend(message.bytes().filter(u8::is_ascii));
    code.extend_from_slice(b"\r\n\0");
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_fits_into_boot_sectors() {
        // MBR: Code vor der Partitionstabelle (Offset 440). FAT32-Bootsektor: 0x5a bis 510.
        assert!(bios_message(0, UEFI_ONLY_DRIVE).len() <= 440);
        assert!(bios_message(0x5a, NOT_BOOTABLE_PARTITION).len() <= 510 - 0x5a);
    }

    #[test]
    fn points_to_its_message() {
        let code = bios_message(0x5a, "x");
        assert_eq!(u16::from_le_bytes([code[6], code[7]]), 0x7c00 + 0x5a + 25);
        assert_eq!(&code[25..30], b"\r\nx\r\n");
    }
}
