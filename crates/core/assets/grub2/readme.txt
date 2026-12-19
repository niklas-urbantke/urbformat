GRUB 2 boot images for the BIOS boot of ISOs that start via GRUB (i386-pc)

boot.img       MBR boot code, from the Rufus repository (res/grub2/boot.img,
               commit of 2026-12-19), the jump at 0x66 is replaced by NOPs as
               grub-setup does for hard disks.
core-2.12.img  core.img for GRUB 2.12 (e.g. Ubuntu 24.04), from
               https://rufus.ie/files/grub-2.12/core.img
core-2.14.img  core.img for GRUB 2.14, from https://rufus.ie/files/grub-2.14/core.img
core-2.16.img  core.img for GRUB 2.16, identical to res/grub2/core.img in the
               Rufus repository and https://rufus.ie/files/grub-2.16/core.img

The core images come with signatures (core.img.sig) made with the key whose
modulus is in Rufus src/pki.c (RSA-2048, PKCS#1 v1.5, SHA-256); all three were
verified before they were added.

SHA-256:
b31c4cf688e8e16ddd177b619c20b049940bab5c675f877a1aa84a15e1e6e2e6  boot.img
15902895487c084c8f574666c31e7fa399d05b831fd61c1e3c3eee69d6576924  core-2.12.img
9a2c946704017fa8dc4e03a8a58d754d2d1607c2d2cd74f0e2920133f1192809  core-2.14.img
5f3ec6f568fc07e36f108463c2de0a8287e9650dd0bdd8b9879cb4faf0f13882  core-2.16.img

According to Rufus res/grub2/readme.txt they are built from the GNU GRUB
release tarball with
    ./configure --disable-nls --enable-boot-time
    grub-mkimage -v -O i386-pc -d. -p(hd0,msdos1)/boot/grub \
        biosdisk fat exfat ext2 ntfs ntfscomp part_msdos -o core.img
so they read FAT, exFAT, ext2/3/4 and NTFS and load the remaining modules
from /boot/grub/i386-pc of the first MBR partition, which therefore has to
come from the same GRUB version.

License: GNU GRUB is licensed under the GNU General Public License version 3
or later. Source code: https://ftp.gnu.org/gnu/grub/ (grub-2.12.tar.xz,
grub-2.14.tar.xz, grub-2.16.tar.xz).
