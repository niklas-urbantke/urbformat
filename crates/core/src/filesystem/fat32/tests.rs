// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes small volumes and reads them back with fatfs and, where installed,
//! checks them with fsck.fat.

use std::io::Cursor;
use std::process::Command;

use super::*;
use crate::filesystem::FatReader;

const SIZE: u64 = 40 * 1024 * 1024;

fn path(text: &str) -> Vec<String> {
    text.split('/').map(str::to_string).collect()
}

fn contents(index: usize) -> Vec<u8> {
    (0..index * 37 + 3).map(|i| (i * 7 + index) as u8).collect()
}

/// Volume with nested directories, long names and a directory that needs
/// several clusters.
fn sample_volume() -> Cursor<Vec<u8>> {
    let mut disk = Cursor::new(vec![0xa5u8; SIZE as usize]);
    {
        let slice = PartitionSlice::new(&mut disk, 0, SIZE).unwrap();
        let mut writer = Fat32Writer::new(slice, SIZE, 512, "Sample Stick", 2048).unwrap();
        writer.create_dir(&path("EFI")).unwrap();
        writer.create_dir(&path("EFI/BOOT")).unwrap();
        writer.write_file(&path("EFI/BOOT/BOOTX64.EFI"), 5, &mut |out| Ok(out.write_all(b"MZ123")?)).unwrap();
        writer.create_dir(&path("boot")).unwrap();
        writer.create_dir(&path("boot/grub")).unwrap();
        writer.write_file(&path("boot/grub/grub.cfg"), 0, &mut |_| Ok(())).unwrap();
        writer.create_dir(&path("many")).unwrap();
        for index in 0..60 {
            let data = contents(index);
            let name = format!("many/A rather long file name number {index}.bin");
            writer.write_file(&path(&name), data.len() as u64, &mut |out| Ok(out.write_all(&data)?)).unwrap();
        }
        writer.finish().unwrap();
    }
    disk
}

fn read_back(disk: &mut Cursor<Vec<u8>>, file: &str) -> Vec<u8> {
    let slice = PartitionSlice::new(disk, 0, SIZE).unwrap();
    let mut reader = FatReader::open(slice).unwrap();
    let mut data = Vec::new();
    reader.read_file(&path(file), &mut |input| Ok(input.read_to_end(&mut data).map(|_| ())?)).unwrap();
    data
}

#[test]
fn fatfs_reads_what_was_written() {
    let mut disk = sample_volume();
    {
        let slice = PartitionSlice::new(&mut disk, 0, SIZE).unwrap();
        let reader = FatReader::open(slice).unwrap();
        assert!(reader.is_fat32());
        assert_eq!(reader.volume_label(), "SAMPLE STIC");
        assert_eq!(reader.list("").unwrap(), ["EFI", "boot", "many"]);
        assert_eq!(reader.list("many").unwrap().len(), 60);
    }
    assert_eq!(read_back(&mut disk, "EFI/BOOT/BOOTX64.EFI"), b"MZ123");
    assert_eq!(read_back(&mut disk, "efi/boot/bootx64.efi"), b"MZ123");
    assert!(read_back(&mut disk, "boot/grub/grub.cfg").is_empty());
    for index in [0, 17, 59] {
        assert_eq!(read_back(&mut disk, &format!("many/A rather long file name number {index}.bin")), contents(index));
    }
}

#[test]
fn passes_fsck_where_available() {
    let Ok(output) = Command::new("fsck.fat").arg("--help").output() else {
        eprintln!("fsck.fat not installed, check skipped");
        return;
    };
    drop(output);
    let disk = sample_volume();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), disk.into_inner()).unwrap();
    let result = Command::new("fsck.fat").arg("-n").arg("-v").arg(file.path()).output().unwrap();
    let report = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success(), "fsck.fat reported problems:\n{report}");
    assert!(!report.contains("Free cluster summary wrong"), "{report}");
}

#[test]
fn refuses_overlong_contents_and_duplicates() {
    let mut disk = Cursor::new(vec![0u8; SIZE as usize]);
    let slice = PartitionSlice::new(&mut disk, 0, SIZE).unwrap();
    let mut writer = Fat32Writer::new(slice, SIZE, 512, "T", 0).unwrap();
    let too_long = writer.write_file(&path("a.txt"), 2, &mut |out| Ok(out.write_all(b"abc")?));
    assert!(too_long.is_err());
    writer.write_file(&path("b.txt"), 1, &mut |out| Ok(out.write_all(b"b")?)).unwrap();
    assert!(writer.write_file(&path("B.TXT"), 1, &mut |out| Ok(out.write_all(b"b")?)).is_err());
    assert!(writer.write_file(&path("missing/c.txt"), 1, &mut |out| Ok(out.write_all(b"c")?)).is_err());
}

#[test]
fn detects_full_partition() {
    let mut disk = Cursor::new(vec![0u8; SIZE as usize]);
    let slice = PartitionSlice::new(&mut disk, 0, SIZE).unwrap();
    let mut writer = Fat32Writer::new(slice, SIZE, 512, "T", 0).unwrap();
    let result = writer.write_file(&path("huge.bin"), SIZE, &mut |_| Ok(()));
    assert!(matches!(result, Err(Error::FileSystem(_))));
}
