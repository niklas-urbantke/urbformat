// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the exFAT writer. Besides the own reader the volume goes through
//! fsck.exfat and dump.exfat (exfatprogs) when they are installed: fsck
//! checks boot region, FAT chains, bitmap, up-case table, checksums and name
//! hashes independently of this code.

use std::io::{Cursor, Write};
use std::process::Command;

use super::*;
use crate::filesystem::ExfatReader;

const SIZE: u64 = 64 << 20;

fn path(p: &str) -> Vec<String> {
    p.split('/').map(String::from).collect()
}

fn content(seed: usize, size: usize) -> Vec<u8> {
    (0..size).map(|i| (i.wrapping_mul(31) ^ seed) as u8).collect()
}

/// Many names to get directories over several clusters, an empty file,
/// non-ASCII and long names and files larger than a cluster.
fn files() -> Vec<(String, Vec<u8>)> {
    let mut out = vec![
        ("README.TXT".to_string(), b"hello".to_vec()),
        ("leer".to_string(), Vec::new()),
        ("sources/install.wim".to_string(), content(2, 3_000_000)),
        ("sources/Grüße änderung mit einem sehr langen Namen.txt".to_string(), content(3, 5000)),
        ("efi/boot/bootx64.efi".to_string(), content(4, 12_345)),
    ];
    for n in 0..600 {
        out.push((format!("many/file with a rather long name {n:04}.dat"), content(n, n * 7)));
    }
    out
}

fn build(image: &mut Vec<u8>, size: u64, label: &str) {
    image.resize(size as usize, 0);
    let mut cursor = Cursor::new(image);
    let slice = PartitionSlice::new(&mut cursor, 0, size).unwrap();
    let mut writer = ExfatWriter::new(slice, size, 512, label, 2048).unwrap();
    for dir in ["sources", "efi", "efi/boot", "many"] {
        writer.create_dir(&path(dir)).unwrap();
    }
    for (name, data) in files() {
        writer.write_file(&path(&name), data.len() as u64, &mut |w: &mut dyn Write| Ok(w.write_all(&data)?)).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn own_reader_reads_everything_back() {
    let mut image = Vec::new();
    build(&mut image, SIZE, "Große Daten");
    assert_eq!(image[..12 * 512], image[12 * 512..24 * 512], "backup boot region");
    let mut cursor = Cursor::new(&mut image);
    let slice = PartitionSlice::new(&mut cursor, 0, SIZE).unwrap();
    let mut reader = ExfatReader::open(slice).unwrap();
    assert_eq!(reader.volume_label().unwrap(), "Große Daten");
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
    // Groß- und Kleinschreibung spielen beim Suchen keine Rolle.
    reader.read_file(&path("SOURCES/INSTALL.WIM"), &mut |_| Ok(())).unwrap();
}

#[test]
fn refuses_duplicates_and_overfull_volumes() {
    let mut image = vec![0u8; SIZE as usize];
    let mut cursor = Cursor::new(&mut image);
    let slice = PartitionSlice::new(&mut cursor, 0, SIZE).unwrap();
    let mut writer = ExfatWriter::new(slice, SIZE, 512, "X", 2048).unwrap();
    writer.write_file(&path("a.txt"), 1, &mut |w| Ok(w.write_all(b"1")?)).unwrap();
    assert!(writer.write_file(&path("A.TXT"), 1, &mut |w| Ok(w.write_all(b"1")?)).is_err());
    assert!(writer.write_file(&path("big"), SIZE, &mut |_| Ok(())).is_err());
    assert!(writer.write_file(&path("short"), 10, &mut |w| Ok(w.write_all(b"1")?)).is_err());
}

#[test]
fn labels_follow_the_exfat_rules() {
    assert_eq!(exfat_label("Große Daten 2026"), "Große Daten");
    assert_eq!(exfat_label("a:b"), "a_b");
}

/// Runs a tool from exfatprogs on the image, `None` if it is not installed.
fn exfatprogs(tool: &str, args: &[&str], image: &[u8]) -> Option<(bool, String)> {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), image).unwrap();
    let output = Command::new(tool).args(args).arg(file.path()).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr);
    Some((output.status.success(), text))
}

#[test]
fn fsck_exfat_accepts_the_volume() {
    // 64 MiB mit 4-KiB-Clustern und 300 MiB mit 32-KiB-Clustern.
    for size in [SIZE, 300 << 20] {
        let mut image = Vec::new();
        build(&mut image, size, "TESTVOL");
        let Some((ok, text)) = exfatprogs("fsck.exfat", &["-n", "-v"], &image) else {
            eprintln!("fsck.exfat missing, check skipped");
            return;
        };
        assert!(ok, "fsck.exfat failed:\n{text}");
        assert!(!text.contains("ERROR") && !text.contains("corrupted"), "{text}");
        let (ok, text) = exfatprogs("dump.exfat", &[], &image).unwrap();
        assert!(ok, "{text}");
        assert!(text.contains("TESTVOL"), "{text}");
    }
}

#[test]
fn export_image_on_request() {
    // Für Prüfungen von Hand: URBFORMAT_EXFAT_IMAGE=/pfad cargo test export_image
    if let Ok(target) = std::env::var("URBFORMAT_EXFAT_IMAGE") {
        let mut image = Vec::new();
        build(&mut image, SIZE, "TESTVOL");
        std::fs::write(target, image).unwrap();
    }
}
