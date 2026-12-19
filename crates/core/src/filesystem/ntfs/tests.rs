// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the NTFS writer. Besides own checks the volume goes through the
//! ntfs-3g tools when they are installed: ntfsresize checks the cluster
//! bitmap against all run lists, ntfsls and ntfscat read the files back.

use std::io::{Cursor, Write};
use std::process::Command;

use super::*;

const SIZE: u64 = 64 << 20;

fn path(p: &str) -> Vec<String> {
    p.split('/').map(String::from).collect()
}

fn content(seed: usize, size: usize) -> Vec<u8> {
    (0..size).map(|i| (i.wrapping_mul(31) ^ seed) as u8).collect()
}

/// Files of the test volume: many names to get multi-level indexes, plus
/// an empty file, a non-ASCII name and one file larger than a cluster.
fn files() -> Vec<(String, Vec<u8>)> {
    let mut out = vec![
        ("bootmgr".to_string(), content(1, 400_000)),
        ("README.TXT".to_string(), b"hello".to_vec()),
        ("leer".to_string(), Vec::new()),
        ("sources/install.wim".to_string(), content(2, 3_000_000)),
        ("sources/Grüße änderung.txt".to_string(), content(3, 5000)),
        ("efi/boot/bootx64.efi".to_string(), content(4, 12_345)),
    ];
    for n in 0..600 {
        out.push((format!("many/file with a rather long name {n:04}.dat"), content(n, n * 7)));
    }
    out
}

fn build(image: &mut Vec<u8>) {
    image.resize(SIZE as usize, 0);
    let mut cursor = Cursor::new(image);
    let mut writer = NtfsWriter::new(&mut cursor, SIZE, 512, "TESTVOL", 2048).unwrap();
    for dir in ["sources", "efi", "efi/boot", "many"] {
        writer.create_dir(&path(dir)).unwrap();
    }
    for (name, data) in files() {
        writer.write_file(&path(&name), data.len() as u64, &mut |w: &mut dyn Write| Ok(w.write_all(&data)?)).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn boot_sector_and_mirror() {
    let mut image = Vec::new();
    build(&mut image);
    assert_eq!(&image[3..11], b"NTFS    ");
    assert_eq!(&image[510..512], &[0x55, 0xaa]);
    let backup = SIZE as usize - 512;
    assert_eq!(image[..512], image[backup..], "backup boot sector");
    let mft = u64::from_le_bytes(image[0x30..0x38].try_into().unwrap()) as usize * CLUSTER as usize;
    let mirror = u64::from_le_bytes(image[0x38..0x40].try_into().unwrap()) as usize * CLUSTER as usize;
    assert_eq!(image[mft..mft + 4096], image[mirror..mirror + 4096]);
    assert_eq!(&image[mft..mft + 4], b"FILE");
}

#[test]
fn ntfs_crate_reads_everything_back() {
    let mut image = Vec::new();
    build(&mut image);
    let mut cursor = Cursor::new(&mut image);
    let slice = super::super::PartitionSlice::new(&mut cursor, 0, SIZE).unwrap();
    let mut reader = super::super::NtfsReader::open(slice).unwrap();
    assert_eq!(reader.volume_label().unwrap(), "TESTVOL");
    for (name, data) in files() {
        reader
            .read_file(&path(&name), &mut |stored| {
                let mut contents = Vec::new();
                stored.read_to_end(&mut contents)?;
                assert!(contents == data, "content of {name}");
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(reader.list(&path("many")).unwrap().len(), 600);
    let root = reader.list(&[]).unwrap();
    assert!(root.contains(&"$MFT".to_string()) && root.contains(&"bootmgr".to_string()), "{root:?}");
}

#[test]
fn refuses_files_larger_than_the_volume() {
    let mut image = vec![0u8; SIZE as usize];
    let mut cursor = Cursor::new(&mut image);
    let mut writer = NtfsWriter::new(&mut cursor, SIZE, 512, "X", 0).unwrap();
    let result = writer.write_file(&path("big"), SIZE, &mut |_: &mut dyn Write| Ok(()));
    assert!(result.is_err());
}

#[test]
fn dos_names() {
    assert!(is_dos_name("BOOTMGR"));
    assert!(is_dos_name("SETUP.EXE"));
    assert!(!is_dos_name("setup.exe"));
    assert!(!is_dos_name("LONGERNAME.TXT"));
    assert!(!is_dos_name("A.B.C"));
}

fn tool(name: &str) -> bool {
    Command::new(name).arg("--version").output().is_ok()
}

#[test]
fn ntfs_3g_reads_the_volume() {
    if !tool("ntfsls") || !tool("ntfsresize") {
        eprintln!("ntfs-3g tools missing, skipped");
        return;
    }
    let mut image = Vec::new();
    build(&mut image);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ntfs.img");
    std::fs::write(&file, &image).unwrap();

    let check = Command::new("ntfsresize").args(["--check", "--no-progress-bar", "-f"]).arg(&file).output().unwrap();
    let report = String::from_utf8_lossy(&check.stdout).to_string() + &String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success(), "ntfsresize --check:\n{report}");

    for (name, data) in files().iter().filter(|(n, _)| !n.starts_with("many/") || n.ends_with("0599.dat") || n.ends_with("0000.dat")) {
        let output = Command::new("ntfscat").arg("-f").arg(&file).arg(format!("/{name}")).output().unwrap();
        assert!(output.status.success(), "ntfscat {name}: {}", String::from_utf8_lossy(&output.stderr));
        assert!(output.stdout == *data, "content of {name}");
    }
    let listing = Command::new("ntfsls").arg("-f").arg(&file).arg("-p").arg("/many").output().unwrap();
    let names = String::from_utf8_lossy(&listing.stdout);
    assert_eq!(names.lines().filter(|l| l.starts_with("file with")).count(), 600, "{names}");
    assert!(names.lines().all(|l| l.starts_with("file with") || l == "." || l == ".."), "{names}");
    let label = Command::new("ntfslabel").arg("-f").arg(&file).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&label.stdout).trim(), "TESTVOL");
}

/// Writes the test volume to a file for checks by hand: URBFORMAT_NTFS_IMAGE=path.
#[test]
fn export_image_on_request() {
    if let Ok(target) = std::env::var("URBFORMAT_NTFS_IMAGE") {
        let mut image = Vec::new();
        build(&mut image);
        std::fs::write(target, image).unwrap();
    }
}
