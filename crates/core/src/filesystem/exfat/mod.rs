// SPDX-License-Identifier: GPL-3.0-or-later
//! Own exFAT writer, built like the FAT32 writer: every file gets one
//! contiguous run of clusters and is written in large sequential blocks,
//! directories, allocation bitmap and FAT stay in memory until `finish`.
//!
//! The layout follows the exFAT file system specification that Microsoft
//! published in 2019. The FAT holds the chains of all files and directories,
//! so every exFAT implementation can follow them; the shortcut for
//! contiguous files (NoFatChain) is not needed.

mod boot;
mod entries;
pub(super) mod upcase;

use std::collections::{HashMap, HashSet};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};

use boot::Geometry;
use entries::{ATTR_ARCHIVE, ATTR_DIRECTORY, ENTRY_SIZE, FLAG_ALLOCATION_POSSIBLE, MAX_LABEL_UNITS, MAX_NAME_UNITS, SetInfo, Timestamp};

use super::fat32::SharedDosTime as DosTime;
use super::limited::LimitedWriter;
use super::{PartitionSlice, TreeWriter, fat32_file_name};
use crate::{Error, Result};

pub(super) use boot::boot_checksum;
pub(super) use entries::{FLAG_NO_FAT_CHAIN, TYPE_FILE, TYPE_LABEL, TYPE_NAME, TYPE_STREAM, set_checksum};

const END_OF_CHAIN: u32 = 0xffff_ffff;
const MEDIA_ENTRY: u32 = 0xffff_fff8;
const WRITE_BUFFER: usize = 4 * 1024 * 1024;

/// Turns any text into a valid exFAT volume label: at most 11 UTF-16 units,
/// upper and lower case allowed, no characters that Windows forbids.
pub fn exfat_label(label: &str) -> String {
    let mut units = 0;
    let cleaned: String = fat32_file_name(label.trim())
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_LABEL_UNITS
        })
        .collect();
    cleaned.trim_end().to_string()
}

/// A file or directory inside a directory, turned into an entry set at the end.
struct Child {
    name: Vec<u16>,
    upcased: Vec<u16>,
    /// Path of the subdirectory, its size is only known in `finish`.
    directory: Option<Vec<String>>,
    first_cluster: u32,
    size: u64,
}

struct Directory {
    cluster: u32,
    children: Vec<Child>,
    /// Up-cased names, exFAT does not distinguish case.
    names: HashSet<Vec<u16>>,
}

pub struct ExfatWriter<'a, D: Write + Seek> {
    disk: PartitionSlice<'a, D>,
    geometry: Geometry,
    fat: Vec<u32>,
    next_free: u32,
    directories: HashMap<Vec<String>, Directory>,
    label: Vec<u16>,
    serial: u32,
    partition_offset: u64,
    time: Timestamp,
    upcase_table: Vec<u8>,
    bitmap_cluster: u32,
    upcase_cluster: u32,
}

impl<'a, D: Write + Seek> ExfatWriter<'a, D> {
    /// Prepares an empty exFAT file system. `partition_offset` is the start
    /// of the partition in sectors.
    pub fn new(disk: PartitionSlice<'a, D>, size: u64, bytes_per_sector: u32, label: &str, partition_offset: u64) -> Result<Self> {
        let geometry = Geometry::compute(size, bytes_per_sector)?;
        let dos = DosTime::now();
        let mut writer = Self {
            disk,
            geometry,
            fat: vec![0u32; geometry.cluster_count as usize + 2],
            next_free: 2,
            directories: HashMap::new(),
            label: exfat_label(label).encode_utf16().collect(),
            serial: u32::from_le_bytes(uuid::Uuid::new_v4().as_bytes()[..4].try_into().unwrap_or_default()),
            partition_offset,
            time: Timestamp { dos: (u32::from(dos.date) << 16) | u32::from(dos.time) },
            upcase_table: upcase::table(),
            bitmap_cluster: 0,
            upcase_cluster: 0,
        };
        writer.fat[0] = MEDIA_ENTRY;
        writer.fat[1] = END_OF_CHAIN;
        // Wie mkfs.exfat: Bitmap, Großschreibungstabelle und Wurzelverzeichnis vorne.
        writer.bitmap_cluster = writer.allocate(writer.clusters_for(writer.bitmap_length()))?;
        writer.upcase_cluster = writer.allocate(writer.clusters_for(writer.upcase_table.len() as u64))?;
        let root = writer.allocate(1)?;
        writer.directories.insert(Vec::new(), Directory { cluster: root, children: Vec::new(), names: HashSet::new() });
        Ok(writer)
    }

    fn bitmap_length(&self) -> u64 {
        u64::from(self.geometry.cluster_count).div_ceil(8)
    }

    fn clusters_for(&self, size: u64) -> u32 {
        size.div_ceil(self.geometry.cluster_bytes()) as u32
    }

    /// Reserves `count` contiguous clusters and chains them in the FAT.
    fn allocate(&mut self, count: u32) -> Result<u32> {
        let first = self.next_free;
        if u64::from(first) + u64::from(count) > u64::from(self.geometry.cluster_count) + 2 {
            return Err(Error::FileSystem("the partition is full".into()));
        }
        for cluster in first..first + count {
            self.fat[cluster as usize] = if cluster + 1 == first + count { END_OF_CHAIN } else { cluster + 1 };
        }
        self.next_free += count;
        Ok(first)
    }

    fn add_child(&mut self, path: &[String], directory: Option<Vec<String>>, first_cluster: u32, size: u64) -> Result<()> {
        let (name, parent) = path.split_last().ok_or_else(|| Error::FileSystem("empty path".into()))?;
        let name: Vec<u16> = fat32_file_name(name).encode_utf16().collect();
        if name.is_empty() || name.len() > MAX_NAME_UNITS {
            return Err(Error::Unsupported(format!("{} has a name exFAT cannot store", path.join("/"))));
        }
        let upcased: Vec<u16> = name.iter().map(|unit| upcase::upcase_unit(*unit)).collect();
        let parent_directory = self
            .directories
            .get_mut(parent)
            .ok_or_else(|| Error::FileSystem(format!("directory {} does not exist", parent.join("/"))))?;
        if !parent_directory.names.insert(upcased.clone()) {
            return Err(Error::FileSystem(format!("{} exists twice (exFAT ignores upper and lower case)", path.join("/"))));
        }
        parent_directory.children.push(Child { name, upcased, directory, first_cluster, size });
        Ok(())
    }

    /// Entries of a directory before its children: label, bitmap and
    /// up-case table live in the root directory.
    fn fixed_entries(&self, root: bool) -> Vec<[u8; ENTRY_SIZE]> {
        if !root {
            return Vec::new();
        }
        vec![
            entries::label_entry(&self.label),
            entries::bitmap_entry(self.bitmap_cluster, self.bitmap_length()),
            entries::upcase_entry(upcase::checksum(&self.upcase_table), self.upcase_cluster, self.upcase_table.len() as u64),
        ]
    }

    /// Writes directories, bitmap, up-case table, FAT and both boot regions.
    pub fn finish(mut self) -> Result<()> {
        let cluster_bytes = self.geometry.cluster_bytes();
        // Erst alle Verzeichnisgrößen festlegen, die Eltern tragen sie in ihre Einträge ein.
        let mut sizes: HashMap<Vec<String>, u64> = HashMap::new();
        let mut chains: Vec<(Vec<String>, Vec<u32>)> = Vec::new();
        let mut paths: Vec<Vec<String>> = self.directories.keys().cloned().collect();
        paths.sort();
        for path in &paths {
            let directory = &self.directories[path];
            let count = self.fixed_entries(path.is_empty()).len()
                + directory.children.iter().map(|child| entries::set_length(&child.name)).sum::<usize>();
            let clusters = ((count * ENTRY_SIZE) as u64).div_ceil(cluster_bytes).max(1) as u32;
            let first = directory.cluster;
            let mut chain = vec![first];
            if clusters > 1 {
                let extra = self.allocate(clusters - 1)?;
                self.fat[first as usize] = extra;
                chain.extend(extra..extra + clusters - 1);
            }
            sizes.insert(path.clone(), u64::from(clusters) * cluster_bytes);
            chains.push((path.clone(), chain));
        }
        for (path, chain) in &chains {
            let directory = &self.directories[path];
            let mut data: Vec<u8> = self.fixed_entries(path.is_empty()).concat();
            for child in &directory.children {
                let (attributes, size) = match &child.directory {
                    Some(sub) => (ATTR_DIRECTORY, sizes[sub]),
                    None => (ATTR_ARCHIVE, child.size),
                };
                data.extend(entries::entry_set(&SetInfo {
                    name: &child.name,
                    upcased: &child.upcased,
                    attributes,
                    first_cluster: child.first_cluster,
                    size,
                    flags: FLAG_ALLOCATION_POSSIBLE,
                    time: self.time,
                }));
            }
            data.resize(chain.len() * cluster_bytes as usize, 0);
            for (cluster, block) in chain.iter().zip(data.chunks(cluster_bytes as usize)) {
                self.disk.seek(SeekFrom::Start(self.geometry.cluster_offset(*cluster)))?;
                self.disk.write_all(block)?;
            }
        }

        // Alles unterhalb von next_free ist belegt, weil nie etwas gelöscht wird.
        let used = self.next_free - 2;
        let mut bitmap = vec![0u8; self.bitmap_length() as usize];
        for cluster in 0..used as usize {
            bitmap[cluster / 8] |= 1 << (cluster % 8);
        }
        self.disk.seek(SeekFrom::Start(self.geometry.cluster_offset(self.bitmap_cluster)))?;
        self.disk.write_all(&bitmap)?;
        self.disk.seek(SeekFrom::Start(self.geometry.cluster_offset(self.upcase_cluster)))?;
        self.disk.write_all(&self.upcase_table)?;

        let fat_bytes: Vec<u8> = self.fat.iter().flat_map(|entry| entry.to_le_bytes()).collect();
        self.disk.seek(SeekFrom::Start(self.geometry.fat_offset_bytes()))?;
        let mut out = BufWriter::with_capacity(WRITE_BUFFER, &mut self.disk);
        out.write_all(&fat_bytes)?;
        io::copy(&mut io::repeat(0).take(self.geometry.fat_length_bytes() - fat_bytes.len() as u64), &mut out)?;
        out.flush()?;
        drop(out);

        let percent = (u64::from(used) * 100 / u64::from(self.geometry.cluster_count).max(1)) as u8;
        let root = self.directories[&Vec::new()].cluster;
        let region = self.geometry.boot_region(self.partition_offset, self.serial, root, percent);
        // Hauptbereich ab Sektor 0, Sicherung ab Sektor 12.
        for base in [0, region.len() as u64] {
            self.disk.seek(SeekFrom::Start(base))?;
            self.disk.write_all(&region)?;
        }
        self.disk.flush()?;
        Ok(())
    }
}

impl<D: Write + Seek> TreeWriter for ExfatWriter<'_, D> {
    fn create_dir(&mut self, path: &[String]) -> Result<()> {
        if self.directories.contains_key(path) {
            return Ok(());
        }
        let cluster = self.allocate(1)?;
        self.add_child(path, Some(path.to_vec()), cluster, 0)?;
        self.directories.insert(path.to_vec(), Directory { cluster, children: Vec::new(), names: HashSet::new() });
        Ok(())
    }

    fn write_file(&mut self, path: &[String], size: u64, fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>) -> Result<()> {
        let clusters = u32::try_from(size.div_ceil(self.geometry.cluster_bytes()))
            .map_err(|_| Error::FileSystem(format!("{} is larger than the partition", path.join("/"))))?;
        let first = if clusters == 0 { 0 } else { self.allocate(clusters)? };
        self.add_child(path, None, first, size)?;
        if clusters == 0 {
            return Ok(());
        }
        self.disk.seek(SeekFrom::Start(self.geometry.cluster_offset(first)))?;
        let mut limited = LimitedWriter::new(BufWriter::with_capacity(WRITE_BUFFER, &mut self.disk), size);
        fill(&mut limited)?;
        limited.finish(path)
    }
}

#[cfg(test)]
mod tests;
