// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the ext formatter. e2fsck and debugfs (e2fsprogs) check the
//! result independently when they are installed.

use std::io::Cursor;
use std::process::Command;

use super::*;

fn build(size: u64, label: &str, files: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut handle = file.reopen().unwrap();
    handle.set_len(size).unwrap();
    format_ext(&mut handle, size, label, ExtVersion::Ext3, files).unwrap();
    file
}

fn tool(name: &str, args: &[&str]) -> Option<(bool, String)> {
    let output = Command::new(name).args(args).output().ok()?;
    Some((output.status.success(), String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr)))
}

#[test]
fn e2fsck_accepts_the_volume() {
    // Klein (Journal 1024 Blöcke), mittel mit Sicherungskopien und eine Größe mit Restgruppe.
    for size in [64u64 << 20, 1 << 30, (3 << 30) + (77 << 20)] {
        let image = build(size, "persistence", &[("persistence.conf", b"/ union\n")]);
        let path = image.path().to_str().unwrap();
        let Some((ok, text)) = tool("e2fsck", &["-fn", path]) else {
            eprintln!("e2fsck missing, check skipped");
            return;
        };
        assert!(ok, "e2fsck failed for {size}:\n{text}");
        let (_, info) = tool("dumpe2fs", &["-h", path]).unwrap();
        assert!(info.contains("persistence") && info.contains("has_journal"), "{info}");
        let (_, contents) = tool("debugfs", &["-R", "cat /persistence.conf", path]).unwrap();
        assert!(contents.contains("/ union"), "{contents}");
    }
}

#[test]
fn works_without_files() {
    let image = build(256 << 20, "casper-rw", &[]);
    if let Some((ok, text)) = tool("e2fsck", &["-fn", image.path().to_str().unwrap()]) {
        assert!(ok, "{text}");
    }
    let mut handle = image.reopen().unwrap();
    assert!(is_ext(&mut handle).unwrap());
}

#[test]
fn refuses_what_it_cannot_store() {
    let mut disk = Cursor::new(vec![0u8; 64 << 20]);
    let big = vec![0u8; 5000];
    assert!(format_ext(&mut disk, 64 << 20, "x", ExtVersion::Ext3, &[("big", &big)]).is_err());
    assert!(format_ext(&mut disk, 64 << 20, "x", ExtVersion::Ext3, &[("a/b", b"1")]).is_err());
    assert!(format_ext(&mut Cursor::new(vec![0u8; 1 << 20]), 1 << 20, "x", ExtVersion::Ext4, &[]).is_err());
    assert_eq!(ext_label("ein sehr langer Name äöü"), "ein sehr langer ");
}

#[test]
fn export_image_on_request() {
    // Für Prüfungen von Hand: URBFORMAT_EXT_IMAGE=/pfad cargo test export_image
    if let Ok(target) = std::env::var("URBFORMAT_EXT_IMAGE") {
        let size = 2u64 << 30;
        let mut file = std::fs::File::create(target).unwrap();
        file.set_len(size).unwrap();
        format_ext(&mut file, size, "persistence", ExtVersion::Ext4, &[("persistence.conf", b"/ union\n")]).unwrap();
    }
}

#[test]
fn every_version_passes_e2fsck() {
    for (version, feature, missing) in [
        (ExtVersion::Ext2, "ext_attr", "has_journal"),
        (ExtVersion::Ext3, "has_journal", "extent"),
        (ExtVersion::Ext4, "extent", "metadata_csum"),
    ] {
        let size = (1u64 << 30) + (5 << 20);
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut handle = file.reopen().unwrap();
        handle.set_len(size).unwrap();
        format_ext(&mut handle, size, "Daten", version, &[]).unwrap();
        let path = file.path().to_str().unwrap();
        let Some((ok, text)) = tool("e2fsck", &["-fn", path]) else {
            eprintln!("e2fsck missing, check skipped");
            return;
        };
        assert!(ok, "e2fsck failed for {version:?}:\n{text}");
        let (_, info) = tool("dumpe2fs", &["-h", path]).unwrap();
        let features = info.lines().find(|l| l.starts_with("Filesystem features:")).unwrap_or_default().to_string();
        assert!(features.contains(feature) && !features.contains(missing), "{version:?}: {features}");
        assert!(info.contains("Daten"), "{info}");
    }
}
