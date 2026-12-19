#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Boot tests for images and drives written by urbformat.

Builds a small hybrid test ISO (BIOS via isolinux, UEFI via systemd-boot) and
checks in QEMU whether an image boots. Each boot path prints a marker on the
serial console, which the test waits for.

Usage:
    boot_test.py make-iso OUTPUT.iso     build the test ISO
    boot_test.py boot IMAGE [--bios] [--uefi]
                                         boot IMAGE as USB stick, default: both
    boot_test.py boot-dos IMAGE          boot a FreeDOS stick via BIOS

Needs xorriso, syslinux, systemd-boot, mtools, qemu-system-x86 and OVMF
(Arch: syslinux, systemd, edk2-ovmf; Ubuntu: isolinux, syslinux-common,
systemd-boot-efi, ovmf).
Linux only, this is a developer tool and not part of the CI.
"""

import argparse
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

# Titel des Syslinux-Menüs: erscheint auf der seriellen Konsole erst, wenn die
# Konfiguration gelesen und menu.c32 samt Bibliotheken aus dem ISO geladen ist.
# Das gilt für ISOLINUX (DD-Modus) wie für SYSLINUX (ISO-Modus von urbformat).
BIOS_MARKER = "URBFORMAT_BIOS_OK"
UEFI_MARKER = "URBFORMAT_UEFI_OK"
# Wird nur für den Test an AUTOEXEC.BAT einer Kopie angehängt: FreeDOS hat
# dann Kernel, Shell und AUTOEXEC.BAT geladen.
DOS_MARKER = "URBFORMAT_DOS_OK"
VOLUME_LABEL = "URBTEST"

def find(*candidates):
    """Erster vorhandener Pfad: Arch und Debian/Ubuntu legen die Dateien verschieden ab."""
    for candidate in candidates:
        if Path(candidate).exists():
            return Path(candidate)
    return Path(candidates[0])


ISOLINUX_BIN = find("/usr/lib/syslinux/bios/isolinux.bin", "/usr/lib/ISOLINUX/isolinux.bin")
SYSLINUX_MODULES = find("/usr/lib/syslinux/bios", "/usr/lib/syslinux/modules/bios")
MENU_MODULES = ["ldlinux.c32", "menu.c32", "libutil.c32", "libcom32.c32"]
ISOHYBRID_MBR = find("/usr/lib/syslinux/bios/isohdpfx.bin", "/usr/lib/ISOLINUX/isohdpfx.bin")
SYSTEMD_BOOT = find("/usr/lib/systemd/boot/efi/systemd-bootx64.efi")
OVMF_CODE = find("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/OVMF/OVMF_CODE_4M.fd")
OVMF_VARS = find("/usr/share/edk2/x64/OVMF_VARS.4m.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd")

ISOLINUX_CONFIG = f"""SERIAL 0 115200
UI menu.c32
MENU TITLE {BIOS_MARKER}
TIMEOUT 0
LABEL test
  MENU LABEL Test entry
  KERNEL /nothing
"""

LOADER_CONFIG = "timeout menu-force\nconsole-mode keep\n"
# systemd-boot blendet Einträge aus, die auf sich selbst zeigen. Deshalb verweist
# der Eintrag auf eine andere EFI-Datei, die nur vorhanden sein muss.
LINUX_STUB = Path("/usr/lib/systemd/boot/efi/linuxx64.efi.stub")
LOADER_ENTRY = f"title {UEFI_MARKER}\nefi /EFI/test/marker.efi\n"


def run(command, **kwargs):
    subprocess.run(command, check=True, **kwargs)


def add_uefi_files(root):
    """Legt systemd-boot samt Menüeintrag unter root ab."""
    (root / "EFI/BOOT").mkdir(parents=True, exist_ok=True)
    shutil.copy(SYSTEMD_BOOT, root / "EFI/BOOT/BOOTX64.EFI")
    (root / "EFI/test").mkdir(parents=True, exist_ok=True)
    shutil.copy(LINUX_STUB, root / "EFI/test/marker.efi")
    (root / "loader/entries").mkdir(parents=True, exist_ok=True)
    (root / "loader/loader.conf").write_text(LOADER_CONFIG)
    (root / "loader/entries/test.conf").write_text(LOADER_ENTRY)


def make_efi_image(tree, path):
    """FAT-Image für den El-Torito-UEFI-Eintrag, mit denselben Dateien wie im ISO."""
    run(["mformat", "-C", "-T", "16384", "-i", str(path), "::"])
    for directory in ["EFI", "EFI/BOOT", "EFI/test", "loader", "loader/entries"]:
        run(["mmd", "-i", str(path), f"::{directory}"])
    for file in ["EFI/BOOT/BOOTX64.EFI", "EFI/test/marker.efi", "loader/loader.conf", "loader/entries/test.conf"]:
        run(["mcopy", "-i", str(path), str(tree / file), f"::{file}"])


def make_iso(output):
    with tempfile.TemporaryDirectory() as temp:
        tree = Path(temp) / "tree"
        (tree / "isolinux").mkdir(parents=True)
        shutil.copy(ISOLINUX_BIN, tree / "isolinux" / ISOLINUX_BIN.name)
        for module in MENU_MODULES:
            shutil.copy(SYSLINUX_MODULES / module, tree / "isolinux" / module)
        (tree / "isolinux/isolinux.cfg").write_text(ISOLINUX_CONFIG)
        add_uefi_files(tree)
        make_efi_image(tree, tree / "efiboot.img")
        (tree / "README.TXT").write_text("urbformat boot test image\n")
        run([
            "xorriso", "-as", "mkisofs", "-quiet", "-o", str(output), "-V", VOLUME_LABEL, "-J", "-R",
            "-isohybrid-mbr", str(ISOHYBRID_MBR),
            "-b", "isolinux/isolinux.bin", "-c", "isolinux/boot.cat",
            "-no-emul-boot", "-boot-load-size", "4", "-boot-info-table",
            "-eltorito-alt-boot", "-e", "efiboot.img", "-no-emul-boot", "-isohybrid-gpt-basdat",
            str(tree),
        ])


def boot_dos(image):
    """Hängt an AUTOEXEC.BAT einer Kopie eine Ausgabe auf COM1 an und startet sie per BIOS."""
    with tempfile.TemporaryDirectory() as temp:
        copy = Path(temp) / "dos.img"
        shutil.copy(image, copy)
        # Die Partition beginnt bei urbformat immer bei 1 MiB.
        volume = f"{copy}@@1M"
        autoexec = subprocess.run(["mtype", "-i", volume, "::/AUTOEXEC.BAT"], check=True, capture_output=True).stdout
        patched = Path(temp) / "AUTOEXEC.BAT"
        patched.write_bytes(autoexec + f"ECHO {DOS_MARKER}>COM1\r\n".encode())
        run(["mcopy", "-o", "-i", volume, str(patched), "::/AUTOEXEC.BAT"])
        return boot(copy, uefi=False, marker=DOS_MARKER)


def boot(image, uefi, timeout=40, marker=None):
    """Startet image als USB-Stick in QEMU und wartet auf die Markierung."""
    marker = marker or (UEFI_MARKER if uefi else BIOS_MARKER)
    with tempfile.TemporaryDirectory() as temp:
        log = Path(temp) / "serial.log"
        command = [
            "qemu-system-x86_64", "-m", "256", "-display", "none", "-monitor", "none",
            "-serial", f"file:{log}", "-no-reboot",
            "-drive", f"file={image},format=raw,if=none,id=stick,readonly=on",
            "-device", "qemu-xhci", "-device", "usb-storage,drive=stick,bootindex=0",
        ]
        if Path("/dev/kvm").exists():
            command += ["-enable-kvm", "-cpu", "host"]
        if uefi:
            vars_copy = Path(temp) / "vars.fd"
            shutil.copy(OVMF_VARS, vars_copy)
            command += [
                "-drive", f"if=pflash,format=raw,readonly=on,file={OVMF_CODE}",
                "-drive", f"if=pflash,format=raw,file={vars_copy}",
            ]
        process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        found = False
        deadline = time.monotonic() + timeout
        try:
            while time.monotonic() < deadline and process.poll() is None:
                if log.exists() and marker in log.read_text(errors="replace"):
                    found = True
                    break
                time.sleep(0.5)
        finally:
            process.kill()
            process.wait()
        return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    make = commands.add_parser("make-iso")
    make.add_argument("output", type=Path)
    boot_parser = commands.add_parser("boot")
    boot_parser.add_argument("image", type=Path)
    boot_parser.add_argument("--bios", action="store_true")
    boot_parser.add_argument("--uefi", action="store_true")
    dos_parser = commands.add_parser("boot-dos")
    dos_parser.add_argument("image", type=Path)
    args = parser.parse_args()

    if args.command == "make-iso":
        make_iso(args.output)
        print(f"Test-ISO erstellt: {args.output}")
        return 0
    if args.command == "boot-dos":
        ok = boot_dos(args.image)
        print(f"FreeDOS: {'bootet' if ok else 'FEHLER, keine Markierung gesehen'}")
        return 0 if ok else 1

    modes = [("BIOS", False), ("UEFI", True)]
    if args.bios or args.uefi:
        modes = [m for m in modes if (m[1] and args.uefi) or (not m[1] and args.bios)]
    failed = False
    for name, uefi in modes:
        ok = boot(args.image, uefi)
        print(f"{name}: {'bootet' if ok else 'FEHLER, keine Markierung gesehen'}")
        failed |= not ok
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
