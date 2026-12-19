// SPDX-License-Identifier: GPL-3.0-or-later
//! Just enough of the ZIP format to stream a disk image out of an archive
//! with a single file, stored or deflated, ZIP64 included. The layout comes
//! from PKWARE's APPNOTE.TXT. Archives with several files are refused:
//! which one to write would be a guess.

use std::io::{self, Read, Seek, SeekFrom};

use crate::{Error, Result};

const END_OF_CENTRAL_DIRECTORY: u32 = 0x0605_4b50;
const ZIP64_END_LOCATOR: u32 = 0x0706_4b50;
const ZIP64_END_OF_CENTRAL_DIRECTORY: u32 = 0x0606_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const LOCAL_HEADER: u32 = 0x0403_4b50;
const ZIP64_EXTRA: u16 = 0x0001;
/// The end record is 22 bytes plus a comment of up to 64 KiB.
const MAX_END_SEARCH: u64 = 22 + 0xffff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Stored,
    Deflated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub method: Method,
    /// Where the compressed data starts in the archive.
    pub data_offset: u64,
    pub compressed_size: u64,
    pub size: u64,
}

fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn u64_at(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap())
}

fn invalid(message: &str) -> Error {
    Error::Io(io::Error::new(io::ErrorKind::InvalidData, format!("ZIP: {message}")))
}

fn read_at<R: Read + Seek>(file: &mut R, offset: u64, length: usize) -> Result<Vec<u8>> {
    let mut data = vec![0u8; length];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut data)?;
    Ok(data)
}

/// Finds the only file of the archive.
pub fn single_entry<R: Read + Seek>(file: &mut R) -> Result<Entry> {
    let length = file.seek(SeekFrom::End(0))?;
    let search = MAX_END_SEARCH.min(length);
    let tail = read_at(file, length - search, search as usize)?;
    let end = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| u32_at(&tail, i) == END_OF_CENTRAL_DIRECTORY)
        .ok_or_else(|| invalid("end of the central directory not found"))?;
    let end_offset = length - search + end as u64;
    let mut entries = u64::from(u16_at(&tail, end + 10));
    let mut directory = u64::from(u32_at(&tail, end + 16));
    if entries == 0xffff || directory == 0xffff_ffff {
        // ZIP64: der Locator steht direkt vor dem klassischen Endsatz.
        let locator = read_at(file, end_offset.checked_sub(20).ok_or_else(|| invalid("ZIP64 locator missing"))?, 20)?;
        if u32_at(&locator, 0) != ZIP64_END_LOCATOR {
            return Err(invalid("ZIP64 locator missing"));
        }
        let record = read_at(file, u64_at(&locator, 8), 56)?;
        if u32_at(&record, 0) != ZIP64_END_OF_CENTRAL_DIRECTORY {
            return Err(invalid("ZIP64 end record missing"));
        }
        entries = u64_at(&record, 32);
        directory = u64_at(&record, 48);
    }
    if entries != 1 {
        return Err(Error::Unsupported(format!("the ZIP archive holds {entries} files, urbformat writes archives with exactly one image")));
    }

    let header = read_at(file, directory, 46)?;
    if u32_at(&header, 0) != CENTRAL_HEADER {
        return Err(invalid("central directory header missing"));
    }
    let flags = u16_at(&header, 8);
    if flags & 0x1 != 0 {
        return Err(Error::Unsupported("encrypted ZIP archives are not supported".into()));
    }
    let method = match u16_at(&header, 10) {
        0 => Method::Stored,
        8 => Method::Deflated,
        other => return Err(Error::Unsupported(format!("ZIP compression method {other} is not supported, only deflate"))),
    };
    let mut compressed_size = u64::from(u32_at(&header, 20));
    let mut size = u64::from(u32_at(&header, 24));
    let name_length = usize::from(u16_at(&header, 28));
    let extra_length = usize::from(u16_at(&header, 30));
    let mut local_offset = u64::from(u32_at(&header, 42));
    let rest = read_at(file, directory + 46, name_length + extra_length)?;
    let name = String::from_utf8_lossy(&rest[..name_length]).into_owned();

    // Im ZIP64-Zusatzfeld stehen nur die Werte, die im Kopf 0xffffffff sind, in fester Reihenfolge.
    let mut extra = &rest[name_length..];
    while extra.len() >= 4 {
        let id = u16_at(extra, 0);
        let field_length = usize::from(u16_at(extra, 2)).min(extra.len() - 4);
        let mut field = &extra[4..4 + field_length];
        if id == ZIP64_EXTRA {
            for value in [&mut size, &mut compressed_size, &mut local_offset] {
                if *value == 0xffff_ffff && field.len() >= 8 {
                    *value = u64_at(field, 0);
                    field = &field[8..];
                }
            }
        }
        extra = &extra[4 + field_length..];
    }

    let local = read_at(file, local_offset, 30)?;
    if u32_at(&local, 0) != LOCAL_HEADER {
        return Err(invalid("local file header missing"));
    }
    let data_offset = local_offset + 30 + u64::from(u16_at(&local, 26)) + u64::from(u16_at(&local, 28));
    Ok(Entry { name, method, data_offset, compressed_size, size })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// Builds an archive the way common tools do, optionally with ZIP64 fields.
    fn archive(files: &[(&str, &[u8])], deflate: bool, zip64: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let offset = out.len() as u32;
            let compressed = if deflate {
                let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
                encoder.write_all(data).unwrap();
                encoder.finish().unwrap()
            } else {
                data.to_vec()
            };
            let crc = crc32fast::hash(data);
            let method: u16 = if deflate { 8 } else { 0 };
            let (size_field, compressed_field) = if zip64 { (0xffff_ffff, 0xffff_ffff) } else { (data.len() as u32, compressed.len() as u32) };
            let mut extra = Vec::new();
            if zip64 {
                extra.extend_from_slice(&ZIP64_EXTRA.to_le_bytes());
                extra.extend_from_slice(&16u16.to_le_bytes());
                extra.extend_from_slice(&(data.len() as u64).to_le_bytes());
                extra.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
            }
            let mut local = Vec::new();
            local.extend_from_slice(&LOCAL_HEADER.to_le_bytes());
            local.extend_from_slice(&[45, 0, 0, 0]);
            local.extend_from_slice(&method.to_le_bytes());
            local.extend_from_slice(&[0; 4]);
            local.extend_from_slice(&crc.to_le_bytes());
            local.extend_from_slice(&compressed_field.to_le_bytes());
            local.extend_from_slice(&size_field.to_le_bytes());
            local.extend_from_slice(&(name.len() as u16).to_le_bytes());
            local.extend_from_slice(&(extra.len() as u16).to_le_bytes());
            local.extend_from_slice(name.as_bytes());
            local.extend_from_slice(&extra);
            out.extend_from_slice(&local);
            out.extend_from_slice(&compressed);
            central.extend_from_slice(&CENTRAL_HEADER.to_le_bytes());
            central.extend_from_slice(&[45, 0, 45, 0, 0, 0]);
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 4]);
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&compressed_field.to_le_bytes());
            central.extend_from_slice(&size_field.to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&(extra.len() as u16).to_le_bytes());
            // Kommentarlänge, Datenträger, interne und externe Attribute
            central.extend_from_slice(&[0; 10]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
            central.extend_from_slice(&extra);
        }
        let directory = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&END_OF_CENTRAL_DIRECTORY.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&directory.to_le_bytes());
        out.extend_from_slice(b"\x05\x00hallo");
        out
    }

    #[test]
    fn finds_the_single_entry() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        for (deflate, zip64) in [(true, false), (false, false), (true, true)] {
            let zip = archive(&[("disk.img", &data)], deflate, zip64);
            let entry = single_entry(&mut Cursor::new(&zip)).unwrap();
            assert_eq!(entry.name, "disk.img");
            assert_eq!(entry.size, data.len() as u64);
            assert_eq!(entry.method, if deflate { Method::Deflated } else { Method::Stored });
            let raw = &zip[entry.data_offset as usize..entry.data_offset as usize + entry.compressed_size as usize];
            let mut unpacked = Vec::new();
            if deflate {
                flate2::read::DeflateDecoder::new(raw).read_to_end(&mut unpacked).unwrap();
            } else {
                unpacked = raw.to_vec();
            }
            assert_eq!(unpacked, data);
        }
    }

    #[test]
    fn refuses_several_files_and_garbage() {
        let zip = archive(&[("a.img", b"aaa"), ("b.img", b"bbb")], true, false);
        assert!(matches!(single_entry(&mut Cursor::new(&zip)), Err(Error::Unsupported(_))));
        assert!(single_entry(&mut Cursor::new(b"PK\x03\x04 nothing else".to_vec())).is_err());
    }

    #[test]
    fn reads_archives_from_the_zip_tool() {
        // Gegenprobe mit einem fremden Packer, wenn er installiert ist.
        let folder = tempfile::tempdir().unwrap();
        let image = folder.path().join("stick.img");
        std::fs::write(&image, vec![7u8; 200_000]).unwrap();
        let archive = folder.path().join("stick.zip");
        let Ok(status) = std::process::Command::new("zip").arg("-jq").arg(&archive).arg(&image).status() else {
            eprintln!("zip missing, check skipped");
            return;
        };
        assert!(status.success());
        let entry = single_entry(&mut std::fs::File::open(&archive).unwrap()).unwrap();
        assert_eq!((entry.name.as_str(), entry.size, entry.method), ("stick.img", 200_000, Method::Deflated));
    }
}
