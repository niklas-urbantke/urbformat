// SPDX-License-Identifier: GPL-3.0-or-later
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;

use super::*;

const MIB: usize = 1024 * 1024;

/// 70 MiB with data in the first and last of three 32-MiB blocks and
/// nothing in between, so that sparse blocks are covered.
fn sample_disk() -> Vec<u8> {
    let mut disk = vec![0u8; 70 * MIB];
    for (index, byte) in disk[..3 * MIB].iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    disk[510] = 0x55;
    disk[511] = 0xaa;
    let tail = disk.len() - MIB;
    disk[tail..].fill(0x5a);
    disk
}

fn read_virtual(path: &Path) -> (BlockMap, Vec<u8>) {
    let mut file = File::open(path).unwrap();
    let map = probe(&mut file).unwrap().expect("a virtual disk");
    let mut reader = VirtualDiskReader::new(file, map.clone());
    let mut data = Vec::new();
    reader.read_to_end(&mut data).unwrap();
    (map, data)
}

/// Converts with qemu-img; `None` without qemu-img.
fn qemu_convert(raw: &Path, out: &Path, args: &[&str]) -> Option<()> {
    let status = Command::new("qemu-img").args(["convert", "-f", "raw"]).args(args).arg(raw).arg(out).status().ok()?;
    assert!(status.success());
    Some(())
}

#[test]
fn reads_what_qemu_img_writes() {
    let folder = tempfile::tempdir().unwrap();
    let raw = folder.path().join("disk.raw");
    std::fs::write(&raw, sample_disk()).unwrap();
    let cases: [(&str, &[&str], VirtualDiskFormat); 4] = [
        ("dynamic.vhdx", &["-O", "vhdx"], VirtualDiskFormat::Vhdx),
        ("fixed.vhdx", &["-O", "vhdx", "-o", "subformat=fixed"], VirtualDiskFormat::Vhdx),
        ("dynamic.vhd", &["-O", "vpc", "-o", "force_size=on"], VirtualDiskFormat::Vhd),
        ("fixed.vhd", &["-O", "vpc", "-o", "subformat=fixed,force_size=on"], VirtualDiskFormat::Vhd),
    ];
    for (name, args, format) in cases {
        let out = folder.path().join(name);
        if qemu_convert(&raw, &out, args).is_none() {
            eprintln!("qemu-img missing, check skipped");
            return;
        }
        let (map, data) = read_virtual(&out);
        assert_eq!(map.format, format, "{name}");
        assert_eq!(data.len(), sample_disk().len(), "{name}");
        assert!(data == sample_disk(), "{name}: contents differ");
    }
}

#[test]
fn plain_images_are_no_virtual_disks() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), sample_disk()).unwrap();
    assert_eq!(probe(&mut File::open(file.path()).unwrap()).unwrap(), None);
}

#[test]
fn writes_a_sparse_vhdx_others_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("backup.vhdx");
    let mut writer = VhdxWriter::new(File::create(&path).unwrap(), sample_disk().len() as u64, [[1; 16], [2; 16], [3; 16]]).unwrap();
    // In ungeraden Stücken schreiben, wie es ein Kopierpuffer tut.
    for chunk in sample_disk().chunks(3 * MIB + 7) {
        writer.write_all(chunk).unwrap();
    }
    writer.finish().unwrap();

    let (map, data) = read_virtual(&path);
    assert_eq!(map.format, VirtualDiskFormat::Vhdx);
    assert!(data == sample_disk());
    // Der leere mittlere Block belegt keinen Platz in der Datei.
    assert_eq!(map.blocks.iter().filter(|block| block.is_some()).count(), 2);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 4 * MIB as u64 + 2 * vhdx_writer::BLOCK_SIZE);

    let Ok(check) = Command::new("qemu-img").args(["check", "-f", "vhdx"]).arg(&path).output() else {
        eprintln!("qemu-img missing, check skipped");
        return;
    };
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stdout));
    let raw = folder.path().join("back.raw");
    assert!(Command::new("qemu-img").args(["convert", "-f", "vhdx", "-O", "raw"]).arg(&path).arg(&raw).status().unwrap().success());
    assert!(std::fs::read(&raw).unwrap() == sample_disk());
}

#[test]
fn a_damaged_first_header_falls_back_to_the_second() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("disk.vhdx");
    let mut writer = VhdxWriter::new(File::create(&path).unwrap(), 4 * MIB as u64, [[1; 16], [2; 16], [3; 16]]).unwrap();
    writer.write_all(&vec![9u8; 4 * MIB]).unwrap();
    writer.finish().unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[2 * 64 * 1024 + 100] ^= 0xff;
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(read_virtual(&path).1, vec![9u8; 4 * MIB]);
    bytes[64 * 1024 + 100] ^= 0xff;
    std::fs::write(&path, &bytes).unwrap();
    assert!(probe(&mut File::open(&path).unwrap()).is_err());
}

#[test]
fn refuses_incomplete_input() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut writer = VhdxWriter::new(file.reopen().unwrap(), 4 * MIB as u64, [[0; 16]; 3]).unwrap();
    writer.write_all(&[1u8; 1000]).unwrap();
    assert!(writer.finish().is_err());
    assert!(VhdxWriter::new(file.reopen().unwrap(), 1000, [[0; 16]; 3]).is_err());
}
