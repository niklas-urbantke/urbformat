// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests against small ISO images assembled in memory.

use std::io::Cursor;

use super::record::build as record;
use super::rockridge::entry;
use super::*;

const DIR: u8 = 0x02;

/// Builds an image from sectors: index 16 is the first volume descriptor.
struct IsoBuilder {
    sectors: Vec<Vec<u8>>,
}

impl IsoBuilder {
    fn new() -> Self {
        Self { sectors: vec![vec![0u8; 2048]; 40] }
    }

    fn put(&mut self, sector: usize, offset: usize, data: &[u8]) {
        self.sectors[sector][offset..offset + data.len()].copy_from_slice(data);
    }

    fn descriptor(&mut self, sector: usize, kind: u8, root: &[u8], escape: &[u8]) {
        self.put(sector, 0, &[kind]);
        self.put(sector, 1, b"CD001");
        self.put(sector, 6, &[1]);
        self.put(sector, 40, b"TESTLABEL                       ");
        self.put(sector, 88, escape);
        self.put(sector, 156, root);
    }

    fn terminator(&mut self, sector: usize) {
        self.put(sector, 0, &[255]);
        self.put(sector, 1, b"CD001");
    }

    fn directory(&mut self, sector: usize, records: &[Vec<u8>]) {
        let mut offset = 0;
        for r in records {
            self.put(sector, offset, r);
            offset += r.len();
        }
    }

    fn finish(self) -> Cursor<Vec<u8>> {
        Cursor::new(self.sectors.concat())
    }
}

fn sp() -> Vec<u8> {
    entry(b"SP", &[0xbe, 0xef, 0])
}

fn nm(name: &str) -> Vec<u8> {
    let mut body = vec![0u8];
    body.extend_from_slice(name.as_bytes());
    entry(b"NM", &body)
}

/// Root (sector 20) with a directory "boot" (21) holding a file, a symlink and
/// a file split into two extents.
fn rock_ridge_image() -> Cursor<Vec<u8>> {
    let mut iso = IsoBuilder::new();
    iso.descriptor(16, 1, &record(20, 2048, DIR, &[0], &[]), &[]);
    iso.terminator(17);
    iso.directory(20, &[
        record(20, 2048, DIR, &[0], &sp()),
        record(20, 2048, DIR, &[1], &[]),
        record(21, 2048, DIR, b"BOOT", &nm("boot")),
        record(30, 5, 0, b"README.TXT;1", &nm("ReadMe.txt")),
    ]);
    let mut link = nm("current");
    link.extend(entry(b"SL", b"\x00\x00\x01."));
    iso.directory(21, &[
        record(21, 2048, DIR, &[0], &[]),
        record(20, 2048, DIR, &[1], &[]),
        record(31, 3, 0, b"CURRENT;1", &link),
        record(32, 2048, 0x80, b"BIG.BIN;1", &nm("big.bin")),
        record(34, 4, 0, b"BIG.BIN;1", &nm("big.bin")),
    ]);
    iso.put(30, 0, b"hello");
    iso.put(32, 0, &[7u8; 2048]);
    iso.put(34, 0, b"tail");
    iso.finish()
}

#[test]
fn reads_rock_ridge_tree() {
    let mut reader = IsoReader::open(rock_ridge_image()).unwrap();
    assert_eq!(reader.naming(), Naming::RockRidge);
    assert_eq!(reader.volume_label(), "TESTLABEL");
    let tree = reader.tree().unwrap();
    let paths: Vec<String> = tree.entries.iter().map(Entry::path_string).collect();
    assert_eq!(paths, ["boot", "ReadMe.txt", "boot/big.bin"]);
    assert_eq!(tree.skipped_symlinks, ["boot/current"]);
    assert_eq!(tree.total_file_size(), 5 + 2048 + 4);
}

#[test]
fn copies_multi_extent_files() {
    let mut reader = IsoReader::open(rock_ridge_image()).unwrap();
    let tree = reader.tree().unwrap();
    let big = tree.find("BOOT/BIG.BIN").unwrap();
    let data = reader.read_file(big).unwrap();
    assert_eq!(data.len(), 2052);
    assert!(data[..2048].iter().all(|&b| b == 7));
    assert_eq!(&data[2048..], b"tail");
    assert_eq!(reader.read_file(tree.find("readme.txt").unwrap()).unwrap(), b"hello");
}

#[test]
fn prefers_joliet_without_rock_ridge() {
    let mut iso = IsoBuilder::new();
    iso.descriptor(16, 1, &record(20, 2048, DIR, &[0], &[]), &[]);
    iso.descriptor(17, 2, &record(22, 2048, DIR, &[0], &[]), b"%/E");
    iso.terminator(18);
    iso.directory(20, &[record(20, 2048, DIR, &[0], &[]), record(30, 1, 0, b"LONGFI~1.TXT;1", &[])]);
    let joliet: Vec<u8> = "Long file name.txt;1".encode_utf16().flat_map(u16::to_be_bytes).collect();
    iso.directory(22, &[record(22, 2048, DIR, &[0], &[]), record(30, 1, 0, &joliet, &[])]);
    let mut reader = IsoReader::open(iso.finish()).unwrap();
    assert_eq!(reader.naming(), Naming::Joliet);
    let tree = reader.tree().unwrap();
    assert_eq!(tree.entries[0].path_string(), "Long file name.txt");
}

#[test]
fn survives_directory_loops() {
    let mut iso = IsoBuilder::new();
    iso.descriptor(16, 1, &record(20, 2048, DIR, &[0], &[]), &[]);
    iso.terminator(17);
    // Ein Unterverzeichnis, das wieder auf die Wurzel zeigt.
    iso.directory(20, &[record(20, 2048, DIR, &[0], &[]), record(20, 2048, DIR, b"LOOP", &[])]);
    let tree = IsoReader::open(iso.finish()).unwrap().tree().unwrap();
    assert_eq!(tree.entries.len(), 1);
}

#[test]
fn rejects_non_iso_data() {
    let data = Cursor::new(vec![0u8; 40 * 2048]);
    assert!(matches!(IsoReader::open(data), Err(Error::InvalidImage(_))));
}
