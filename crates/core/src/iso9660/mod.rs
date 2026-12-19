// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads the file tree of an ISO 9660 image, as needed for ISO mode: list all
//! files and copy their contents.
//!
//! Names come from Rock Ridge if available (Linux ISOs), otherwise from
//! Joliet, otherwise from plain ISO 9660 names. Images with a UDF file system
//! (Windows ISOs) are read through UDF, their ISO 9660 part is a stub.

mod record;
mod rockridge;
mod udf;

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};

use crate::progress::CancelToken;
use crate::{Error, Result};

const SECTOR: u64 = 2048;
const FIRST_DESCRIPTOR: u64 = 16;
/// Upper bound for descriptors and directory sizes, protects against broken images.
const MAX_DESCRIPTORS: u64 = 64;
const MAX_DIRECTORY: u32 = 64 * 1024 * 1024;
const COPY_CHUNK: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    RockRidge,
    Joliet,
    Plain,
    Udf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Extent {
    lba: u32,
    size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Path components below the root, e.g. `["EFI", "BOOT", "BOOTX64.EFI"]`.
    pub path: Vec<String>,
    pub is_dir: bool,
    pub size: u64,
    extents: Vec<Extent>,
    /// Small UDF files can live inside their file entry instead of extents.
    embedded: Option<Vec<u8>>,
}

impl Entry {
    pub fn path_string(&self) -> String {
        self.path.join("/")
    }

    /// Entry without contents, for tests of code that only looks at the tree.
    #[cfg(test)]
    pub(crate) fn for_test(path: &str, is_dir: bool, size: u64) -> Self {
        Entry { path: path.split('/').map(String::from).collect(), is_dir, size, extents: Vec::new(), embedded: None }
    }
}

/// Everything below the root, directories before their contents.
#[derive(Debug, Clone, Default)]
pub struct Tree {
    pub entries: Vec<Entry>,
    /// Symbolic links cannot be stored on FAT, NTFS or exFAT and are left out.
    pub skipped_symlinks: Vec<String>,
}

impl Tree {
    pub fn total_file_size(&self) -> u64 {
        self.entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum()
    }

    /// Finds an entry by path, ignoring case like the FAT file system does.
    pub fn find(&self, path: &str) -> Option<&Entry> {
        let wanted: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
        self.entries.iter().find(|entry| {
            entry.path.len() == wanted.len() && entry.path.iter().zip(&wanted).all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    }
}

pub struct IsoReader<R> {
    reader: R,
    naming: Naming,
    root: Extent,
    susp_skip: usize,
    volume_label: String,
    udf: Option<udf::Volume>,
}

impl<R: Read + Seek> IsoReader<R> {
    pub fn open(mut reader: R) -> Result<Self> {
        let mut primary = None;
        let mut joliet = None;
        let mut volume_label = String::new();
        for index in FIRST_DESCRIPTOR..FIRST_DESCRIPTOR + MAX_DESCRIPTORS {
            let descriptor = read_at(&mut reader, index * SECTOR, SECTOR as usize)?;
            if &descriptor[1..6] != b"CD001" {
                return Err(invalid("not an ISO 9660 image"));
            }
            match descriptor[0] {
                1 if primary.is_none() => {
                    primary = Some(root_extent(&descriptor)?);
                    volume_label = String::from_utf8_lossy(&descriptor[40..72]).trim().to_string();
                }
                // Joliet erkennt man an der Escape-Sequenz für UCS-2 (Ebenen 1 bis 3).
                2 if matches!(&descriptor[88..91], b"%/@" | b"%/C" | b"%/E") => joliet = Some(root_extent(&descriptor)?),
                255 => break,
                _ => {}
            }
        }
        let primary = primary.ok_or_else(|| invalid("no primary volume descriptor"))?;

        let root_directory = read_at(&mut reader, u64::from(primary.lba) * SECTOR, primary.size.min(SECTOR as u32) as usize)?;
        let susp_skip = record::parse(&root_directory).and_then(|dot| rockridge::susp_skip(dot.system_use));

        let (mut naming, root, susp_skip) = match (susp_skip, joliet) {
            (Some(skip), _) => (Naming::RockRidge, primary, skip as usize),
            (None, Some(joliet)) => (Naming::Joliet, joliet, 0),
            (None, None) => (Naming::Plain, primary, 0),
        };
        // Linux-ISOs mit Rock Ridge bleiben bei ISO 9660, auch wenn sie UDF mitbringen.
        let udf = if naming != Naming::RockRidge && udf::detect(&mut reader) { Some(udf::Volume::open(&mut reader)?) } else { None };
        if let Some(volume) = &udf {
            naming = Naming::Udf;
            if !volume.label.is_empty() {
                volume_label = volume.label.clone();
            }
        }
        Ok(Self { reader, naming, root, susp_skip, volume_label, udf })
    }

    pub fn naming(&self) -> Naming {
        self.naming
    }

    pub fn volume_label(&self) -> &str {
        &self.volume_label
    }

    /// Lists the complete tree.
    pub fn tree(&mut self) -> Result<Tree> {
        if let Some(volume) = &self.udf {
            return Ok(Tree { entries: volume.tree(&mut self.reader)?, skipped_symlinks: Vec::new() });
        }
        let mut tree = Tree::default();
        let mut visited = HashSet::new();
        let mut pending = vec![(Vec::new(), self.root)];
        while let Some((path, directory)) = pending.pop() {
            if !visited.insert(directory.lba) {
                continue;
            }
            let mut children = self.read_directory(directory, &path, &mut tree.skipped_symlinks)?;
            // Unterverzeichnisse in umgekehrter Reihenfolge auf den Stapel, damit sie
            // in Verzeichnisreihenfolge bearbeitet werden.
            for child in children.iter().rev().filter(|c| c.is_dir) {
                pending.push((child.path.clone(), child.extents[0]));
            }
            tree.entries.append(&mut children);
        }
        Ok(tree)
    }

    fn read_directory(&mut self, directory: Extent, parent: &[String], symlinks: &mut Vec<String>) -> Result<Vec<Entry>> {
        if directory.size > MAX_DIRECTORY {
            return Err(invalid("directory too large"));
        }
        let data = read_at(&mut self.reader, u64::from(directory.lba) * SECTOR, directory.size as usize)?;
        let mut entries: Vec<Entry> = Vec::new();
        // Mehrteilige Dateien bestehen aus mehreren Einträgen gleichen Namens.
        let mut continues_previous = false;

        for record in record::iterate(&data, SECTOR as usize) {
            if record.is_self_or_parent() {
                continue;
            }
            let (name, attributes) = self.name_of(&record)?;
            if attributes.relocated {
                continue;
            }
            let mut path = parent.to_vec();
            path.push(name);
            if attributes.is_symlink {
                symlinks.push(path.join("/"));
                continue;
            }
            let extent = Extent { lba: record.lba, size: record.size };

            if continues_previous && let Some(last) = entries.last_mut() && last.path == path {
                last.extents.push(extent);
                last.size += u64::from(record.size);
                continues_previous = record.multi_extent;
                continue;
            }
            continues_previous = record.multi_extent;

            let entry = match attributes.child_link {
                // Verschobenes Verzeichnis: der Platzhalter zeigt auf den echten Ort.
                Some(lba) => {
                    let size = self.directory_size(lba)?;
                    Entry { path, is_dir: true, size: 0, extents: vec![Extent { lba, size }], embedded: None }
                }
                None => Entry {
                    path,
                    is_dir: record.is_dir,
                    size: if record.is_dir { 0 } else { u64::from(record.size) },
                    extents: vec![extent],
                    embedded: None,
                },
            };
            entries.push(entry);
        }
        Ok(entries)
    }

    fn name_of(&mut self, record: &record::Record<'_>) -> Result<(String, rockridge::Attributes)> {
        let mut attributes = rockridge::Attributes::default();
        match self.naming {
            Naming::RockRidge => {
                let area = record.system_use.get(self.susp_skip..).unwrap_or(&[]);
                let mut continuation = rockridge::parse(area, &mut attributes);
                // Fortsetzungsbereiche begrenzen, damit kaputte Images keine Endlosschleife erzeugen.
                for _ in 0..16 {
                    let Some(next) = continuation else { break };
                    let offset = u64::from(next.lba) * SECTOR + u64::from(next.offset);
                    let area = read_at(&mut self.reader, offset, next.length.min(SECTOR as u32) as usize)?;
                    continuation = rockridge::parse(&area, &mut attributes);
                }
                let name = attributes.name.clone().unwrap_or_else(|| record::plain_name(record.identifier));
                Ok((name, attributes))
            }
            Naming::Joliet => Ok((record::joliet_name(record.identifier), attributes)),
            Naming::Plain | Naming::Udf => Ok((record::plain_name(record.identifier), attributes)),
        }
    }

    /// Size of a directory, read from its own "." record.
    fn directory_size(&mut self, lba: u32) -> Result<u32> {
        let data = read_at(&mut self.reader, u64::from(lba) * SECTOR, SECTOR as usize)?;
        record::parse(&data).map(|dot| dot.size).ok_or_else(|| invalid("broken relocated directory"))
    }

    /// Copies the contents of a file and reports each chunk with its size.
    pub fn copy_file(
        &mut self,
        entry: &Entry,
        output: &mut dyn Write,
        cancel: &CancelToken,
        on_chunk: &mut dyn FnMut(u64),
    ) -> Result<()> {
        if let Some(data) = &entry.embedded {
            output.write_all(data)?;
            on_chunk(data.len() as u64);
            return Ok(());
        }
        let mut buffer = vec![0u8; COPY_CHUNK];
        // UDF-Bereiche enden auf Blockgrenzen, die Datei selbst nicht unbedingt.
        let mut left = entry.size;
        for extent in &entry.extents {
            self.reader.seek(SeekFrom::Start(u64::from(extent.lba) * SECTOR))?;
            let mut remaining = u64::from(extent.size).min(left);
            left -= remaining;
            while remaining > 0 {
                cancel.check()?;
                let length = remaining.min(COPY_CHUNK as u64) as usize;
                self.reader.read_exact(&mut buffer[..length])?;
                output.write_all(&buffer[..length])?;
                remaining -= length as u64;
                on_chunk(length as u64);
            }
        }
        Ok(())
    }

    /// Reads a whole file into memory, meant for small configuration files.
    pub fn read_file(&mut self, entry: &Entry) -> Result<Vec<u8>> {
        let mut data = Vec::with_capacity(entry.size as usize);
        self.copy_file(entry, &mut data, &CancelToken::new(), &mut |_| {})?;
        Ok(data)
    }
}

fn root_extent(descriptor: &[u8]) -> Result<Extent> {
    let root = record::parse(&descriptor[156..190]).ok_or_else(|| invalid("broken root directory record"))?;
    Ok(Extent { lba: root.lba, size: root.size })
}

fn read_at<R: Read + Seek>(reader: &mut R, offset: u64, length: usize) -> Result<Vec<u8>> {
    reader.seek(SeekFrom::Start(offset))?;
    let mut data = vec![0u8; length];
    reader.read_exact(&mut data)?;
    Ok(data)
}

fn invalid(reason: &str) -> Error {
    Error::InvalidImage(reason.to_string())
}

#[cfg(test)]
mod tests;
