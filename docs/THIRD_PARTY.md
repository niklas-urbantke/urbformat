# Fremder Code und mitgelieferte Komponenten

Jede übernommene Datei und jede mitgelieferte Binärdatei wird hier eingetragen: Herkunft, Version oder
Commit, Lizenz und ob sie verändert wurde. Übernommene Dateien behalten ihre Copyright-Hinweise.
Geänderte Dateien bekommen zusätzlich einen kurzen Hinweis auf die Änderung mit Datum.

## Übernommener Code

| Datei im Projekt | Herkunft | Version/Commit | Lizenz | Geändert |
|---|---|---|---|---|
| `app/ui/vendor/urbdesign/tokens.css`, `components.css`, `icons.svg`, `theme.js` | [urbdesign-basic](https://github.com/niklas-urbantke/urbdesign-basic), eigenes Design-System | `2c9b6d9` (2026-09-14) | eigenes Projekt, keine Lizenzdatei | nein |
| `crates/jobs/src/persistence.rs` | Erkennung, Partitionsbezeichnungen, persistence.conf und Reihenfolge der Kernel-Optionen wie `fix_config` in Rufus `src/iso.c` und `FormatPartition` in `src/format.c`, neu geschrieben | Rufus `bed2c33669` | GPL-3.0-or-later (Vorlage) | neu geschrieben, kein übernommener Text |
| `crates/core/src/secureboot.rs` (SVN-Prüfung) | Ablauf und Mindeststand wie `IsRevokedBySvn` in Rufus `src/hash.c` und `db_sbat_level_txt` in `src/db.h` (`BOOTMGRSECURITYVERSIONNUMBER,0xB0000`), neu geschrieben | Rufus `bed2c33669` (db.h) | GPL-3.0-or-later (Vorlage) | neu geschrieben, kein übernommener Text |
| `crates/core/src/secureboot.rs` (Hash-Berechnung) | Ablauf wie `efi_image_parse` in Rufus `src/hash.c` (aus u-boot `efi_image_loader.c`), nach der Authenticode-Spezifikation neu geschrieben | Rufus `067e3d382a` | GPL-2.0-or-later (Vorlage) | neu geschrieben, kein übernommener Text |
| `crates/core/src/filesystem/ntfs/` | Aufbau der Systemdateien wie `mkntfs.c` aus [ntfs-3g](https://github.com/tuxera/ntfs-3g) (`mkntfs_create_root_structures`, `sd.c`, `layout.h`), in Rust neu geschrieben | ntfs-3g `02314e9497` | GPL-2.0-or-later (Vorlage) | neu geschrieben, kein übernommener Text |
| `crates/core/src/syslinux.rs` | SYSLINUX, `libinstaller/syslxmod.c` und `libinstaller/setadv.c`, nach Rust übertragen | 6.04-pre1 | GPL-2.0-or-later | ja, 2026-12-19: nur FAT32, ohne RAID-, Stupid- und Unterverzeichnis-Modus |

## Mitgelieferte Binärdateien

| Datei im Projekt | Herkunft | Version | Lizenz |
|---|---|---|---|
| `crates/core/assets/syslinux/ldlinux.sys`, `ldlinux.bss`, `ldlinux.c32`, `mbr.bin`, `gptmbr.bin` | SYSLINUX von H. Peter Anvin, vorgebaute Dateien aus `syslinux-6.04-pre1.tar.xz` von [kernel.org](https://mirrors.edge.kernel.org/pub/linux/utils/boot/syslinux/Testing/6.04/) (SHA-256 des Archivs `3f6d50a5...fd631d`, stimmt mit `sha256sums.asc` überein) | 6.04-pre1 | GPL-2.0-or-later, Lizenztext in `crates/core/assets/syslinux/COPYING` |
| `crates/core/assets/freedos/KERNEL.SYS`, `COMMAND.COM`, `DISPLAY.EXE`, `KEYB.EXE`, `KEYBOARD.SYS`, `MODE.COM`, `EGA.CPX` | FreeDOS 1.4 (`FD14-FullUSB.zip`), übernommen aus [Rufus](https://github.com/pbatard/rufus/tree/067e3d382a/res/freedos), Commit `067e3d382a`. KERNEL.SYS ist dort KERNL386.SYS mit eingeschaltetem FORCELBA (Byte 0x0D = 1) | 1.4 | GPL-2.0, Lizenztext in `crates/core/assets/freedos/COPYING` |
| `crates/core/assets/freedos/boot_0x000.bin`, `boot_0x052.bin`, `boot_0x3f0.bin` | FAT32-Bootcode für FreeDOS aus ms-sys in [Rufus](https://github.com/pbatard/rufus/tree/067e3d382a/src/ms-sys/inc) (`br_fat32_0x0.h`, `br_fat32fd_0x52.h`, `br_fat32fd_0x3f0.h`), Copyright Henrik Carlqvist und andere, Änderung für FreeDOS von substring gmbh. Die C-Felder wurden unverändert in Binärdateien umgewandelt | Rufus `067e3d382a` | GPL-2.0-or-later |
| `crates/core/assets/secureboot/dbx_x64.efiauth2`, `dbx_ia32.efiauth2`, `dbx_aarch64.efiauth2`, `dbx_arm.efiauth2` | UEFI-Sperrliste (DBX) von Microsoft, [secureboot_objects](https://github.com/microsoft/secureboot_objects/tree/92b433ecf7/PostSignedObjects/SignedByKEK2023), Commit `92b433ecf7` (2026-09-01). Dieselben Dateien liefert Rufus aus | `92b433ecf7` | BSD-2-Clause-Patent, Lizenztext in `crates/core/assets/secureboot/LICENSE-dbx.txt` |
| `crates/core/assets/secureboot/SbatLevel_Variable.txt` | SBAT-Sperrstände aus [shim](https://github.com/rhboot/shim/blob/e794a71433/SbatLevel_Variable.txt), Commit `e794a71433` (2026-10-27) | `e794a71433` | Datendatei aus shim (BSD-Lizenz des Projekts) |
| `crates/core/assets/ntfs/attrdef.bin`, `upcase.bin`, `upcase_info.bin`, `system_sd.bin`, `system_sd_readonly.bin`, `root_sd.bin`, `sds_head.bin`, `quota_o_root.bin`, `quota_q_root.bin`, `empty_ulongs_root.bin`, `extend_i30_root.bin` | Feste Inhalte der NTFS-Systemdateien ($AttrDef, $UpCase, Sicherheitsbeschreibungen, Indexwurzeln von $Quota, $ObjId, $Reparse und $Extend), ausgelesen aus einem Volume, das `mkntfs` aus ntfs-3g 2026.9.28 (Arch-Linux-Paket) angelegt hat | ntfs-3g 2026.9.28 | GPL-2.0-or-later, Lizenztext in `crates/core/assets/ntfs/COPYING` |
| `crates/core/assets/ntfs/boot_0x054.bin` | NTFS-Bootcode, der BOOTMGR lädt, aus ms-sys in [Rufus](https://github.com/pbatard/rufus/blob/2350489fe9/src/ms-sys/inc/br_ntfs_0x54.h) (`br_ntfs_0x54.h`). Das C-Feld wurde unverändert in eine Binärdatei umgewandelt | Rufus `2350489fe9` | GPL-2.0-or-later |
| `crates/core/assets/grub2/boot.img`, `core-2.12.img`, `core-2.14.img`, `core-2.16.img` | GNU GRUB 2 (i386-pc), Bootcode `boot.img` aus [Rufus](https://github.com/pbatard/rufus/tree/master/res/grub2) `res/grub2/`, die `core.img` von `https://rufus.ie/files/grub-<Version>/core.img`, Signaturen mit dem Schlüssel aus Rufus `src/pki.c` geprüft, Prüfsummen und Bauweise in `crates/core/assets/grub2/readme.txt` | 2.12, 2.14, 2.16 | GPL-3.0-or-later |
| `crates/core/assets/grub4dos/grldr.mbr`, `grldr` | [Grub4DOS](https://github.com/chenall/grub4dos), `grldr.mbr` aus [Rufus](https://github.com/pbatard/rufus/blob/067e3d382a/res/grub/grldr.mbr) `res/grub/`, `grldr` von `https://rufus.ie/files/grub4dos-0.4.6a/grldr` (Signatur mit dem Schlüssel aus Rufus `src/pki.c` geprüft), unverändert, Prüfsummen in `crates/core/assets/grub4dos/readme.txt` | 0.4.6a | GPL-2.0-or-later |
| `crates/core/assets/uefi-shell/shellx64.efi`, `shellaa64.efi`, `shellia32.efi` | UEFI-Shell aus edk2 (TianoCore), vorgebaut vom Projekt [UEFI-Shell](https://github.com/pbatard/UEFI-Shell/releases/tag/26H2), unverändert, Prüfsummen in `crates/core/assets/uefi-shell/readme.txt` | 2.2, edk2-stable202608 (Release 26H2) | BSD-2-Clause-Patent, Lizenztext in `crates/core/assets/uefi-shell/License.txt` |
| `crates/core/assets/uefi-ntfs/uefi-ntfs.img` | FAT-Partition mit UEFI:NTFS von Pete Batard aus [Rufus](https://github.com/pbatard/rufus/blob/2350489fe9/res/uefi/uefi-ntfs.img) (`res/uefi/uefi-ntfs.img`, Git-Blob `ac50eed973`): Bootloader von [uefi-ntfs](https://github.com/pbatard/uefi-ntfs) 2.8 und NTFS-Treiber aus [ntfs-3g](https://github.com/pbatard/ntfs-3g) 1.9, für x86 und ARM64 mit Secure-Boot-Signatur von Microsoft, dazu exFAT-Treiber aus EfiFs 1.12. Beschreibung in `readme.txt` daneben | Rufus `2350489fe9` | GPL-2.0-or-later (uefi-ntfs, ntfs-3g), GPL-3.0-or-later (EfiFs) |

Geändert an `uefi-ntfs.img` ist nur die Datenträgerbezeichnung (`RUFUS_BOOT` wurde zu `UEFI_NTFS`, 2026-12-19), damit der Name Rufus nicht auf den Sticks erscheint. Den Quellcode von UEFI:NTFS und den Treibern gibt es in den genannten Repositorys.

Den Quellcode zu den SYSLINUX-Dateien gibt es im selben Archiv auf kernel.org. Den Quellcode zu den
GRUB-Abbildern gibt es als `grub-2.12.tar.xz`, `grub-2.14.tar.xz` und `grub-2.16.tar.xz` unter
https://ftp.gnu.org/gnu/grub/. Den Quellcode von Grub4DOS gibt es unter
https://github.com/chenall/grub4dos. Den Quellcode der
FreeDOS-Programme enthalten die Pakete von FreeDOS 1.4 unter
https://www.ibiblio.org/pub/micro/pc-stuff/freedos/files/distributions/1.4/.
