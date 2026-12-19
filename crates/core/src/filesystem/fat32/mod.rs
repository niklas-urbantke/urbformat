// SPDX-License-Identifier: GPL-3.0-or-later
//! Own FAT32 writer for copying a known file tree onto an empty partition.
//!
//! Each file gets one contiguous run of clusters and is written in large
//! sequential blocks, which is much faster on USB sticks than allocating
//! cluster by cluster. Directories and the FAT stay in memory and are written
//! at the end. Nothing is ever deleted, so no free space management is needed.

mod dirent;
mod geometry;
mod names;

use std::collections::{HashMap, HashSet};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};

use dirent::{ATTR_ARCHIVE, ATTR_DIRECTORY, ATTR_VOLUME_ID, DosTime, short_entry};
pub use dirent::{ATTR_HIDDEN, ATTR_READ_ONLY, ATTR_SYSTEM};
use geometry::{FAT_COUNT, Geometry, ROOT_CLUSTER};

use super::{PartitionSlice, TreeWriter, fat32_file_name as fat_file_name};
use crate::{Error, Result};


/// Largest file FAT32 can hold.
pub const MAX_FILE_SIZE: u64 = u32::MAX as u64;
const END_OF_CHAIN: u32 = 0x0fff_ffff;
const WRITE_BUFFER: usize = 4 * 1024 * 1024;

/// Turns any text into a valid FAT volume label: at most 11 characters,
/// upper case, no characters that DOS forbids.
pub fn fat_label(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .map(|c| if c.is_ascii_alphanumeric() || " !#$%&'()-@^_`{}~".contains(c) { c } else { '_' })
        .take(11)
        .collect();
    let trimmed = cleaned.trim_end().to_string();
    if trimmed.is_empty() { "NO NAME".to_string() } else { trimmed }
}

struct Directory {
    cluster: u32,
    entries: Vec<[u8; 32]>,
    short_names: HashSet<[u8; 11]>,
    /// Long names in lower case, FAT does not distinguish case.
    long_names: HashSet<String>,
}

pub struct Fat32Writer<'a, D: Write + Seek> {
    disk: PartitionSlice<'a, D>,
    geometry: Geometry,
    fat: Vec<u32>,
    next_free: u32,
    directories: HashMap<Vec<String>, Directory>,
    label: [u8; 11],
    volume_id: u32,
    hidden_sectors: u32,
    time: DosTime,
    /// Boot loader code laid over the first three sectors, see `set_boot_record`.
    boot_record: Vec<(usize, Vec<u8>)>,
}

impl<'a, D: Write + Seek> Fat32Writer<'a, D> {
    /// Prepares an empty FAT32 file system. `hidden_sectors` is the start of
    /// the partition in sectors, some BIOS versions need it.
    pub fn new(disk: PartitionSlice<'a, D>, size: u64, bytes_per_sector: u32, label: &str, hidden_sectors: u32) -> Result<Self> {
        let geometry = Geometry::compute(size, bytes_per_sector)?;
        let mut label_bytes = [b' '; 11];
        for (target, byte) in label_bytes.iter_mut().zip(fat_label(label).bytes()) {
            *target = byte;
        }
        let mut fat = vec![0u32; geometry.clusters as usize + 2];
        fat[..2].copy_from_slice(&Geometry::reserved_fat_entries());
        let mut writer = Self {
            disk,
            geometry,
            fat,
            next_free: ROOT_CLUSTER,
            directories: HashMap::new(),
            label: label_bytes,
            volume_id: u32::from_le_bytes(uuid::Uuid::new_v4().as_bytes()[..4].try_into().unwrap_or_default()),
            hidden_sectors,
            time: DosTime::now(),
            boot_record: Vec::new(),
        };
        let root = writer.allocate(1)?;
        let mut root_directory = Directory { cluster: root, entries: Vec::new(), short_names: HashSet::new(), long_names: HashSet::new() };
        root_directory.entries.push(short_entry(&label_bytes, ATTR_VOLUME_ID, 0, 0, 0, writer.time));
        writer.directories.insert(Vec::new(), root_directory);
        Ok(writer)
    }

    #[cfg(test)]
    pub fn geometry(&self) -> Geometry {
        self.geometry
    }

    /// Reserves `count` contiguous clusters and chains them in the FAT.
    fn allocate(&mut self, count: u32) -> Result<u32> {
        let first = self.next_free;
        let end = u64::from(first) + u64::from(count);
        if end > u64::from(self.geometry.clusters) + 2 {
            return Err(Error::FileSystem("the partition is full".into()));
        }
        for cluster in first..first + count {
            self.fat[cluster as usize] = if cluster + 1 == first + count { END_OF_CHAIN } else { cluster + 1 };
        }
        self.next_free += count;
        Ok(first)
    }

    fn clusters_for(&self, size: u64) -> u32 {
        size.div_ceil(self.geometry.cluster_bytes()) as u32
    }

    /// Adds an entry to the parent directory of `path`.
    fn add_entry(&mut self, path: &[String], attributes: u8, cluster: u32, size: u32) -> Result<()> {
        let (name, parent) = path.split_last().ok_or_else(|| Error::FileSystem("empty path".into()))?;
        let name = fat_file_name(name);
        let time = self.time;
        let directory = self
            .directories
            .get_mut(parent)
            .ok_or_else(|| Error::FileSystem(format!("directory {} does not exist", parent.join("/"))))?;
        if !directory.long_names.insert(name.to_lowercase()) {
            return Err(Error::FileSystem(format!("{} exists twice (FAT ignores upper and lower case)", path.join("/"))));
        }
        let entry_name = names::entry_name(&name, &mut directory.short_names);
        if let Some(long) = &entry_name.long {
            directory.entries.extend(names::long_name_entries(long, &entry_name.short));
        }
        directory.entries.push(short_entry(&entry_name.short, attributes, entry_name.case_flags, cluster, size, time));
        Ok(())
    }

    /// Writes directories, both FAT copies and the boot sectors.
    pub fn finish(mut self) -> Result<()> {
        let mut directories: Vec<(Vec<String>, Directory)> = self.directories.drain().collect();
        directories.sort_by(|a, b| a.0.cmp(&b.0));
        let cluster_bytes = self.geometry.cluster_bytes();
        for (_, directory) in &directories {
            let mut data: Vec<u8> = directory.entries.concat();
            let clusters = (data.len() as u64).div_ceil(cluster_bytes).max(1) as u32;
            data.resize((u64::from(clusters) * cluster_bytes) as usize, 0);
            // Der erste Cluster steht schon fest, weitere kommen ans Ende der Kette.
            let mut chain = vec![directory.cluster];
            if clusters > 1 {
                let extra = self.allocate(clusters - 1)?;
                self.fat[directory.cluster as usize] = extra;
                chain.extend(extra..extra + clusters - 1);
            }
            for (cluster, block) in chain.iter().zip(data.chunks(cluster_bytes as usize)) {
                self.disk.seek(SeekFrom::Start(self.geometry.cluster_offset(*cluster)))?;
                self.disk.write_all(block)?;
            }
        }

        let fat_bytes: Vec<u8> = self.fat.iter().flat_map(|entry| entry.to_le_bytes()).collect();
        let fat_length = u64::from(self.geometry.fat_sectors) * u64::from(self.geometry.bytes_per_sector);
        for copy in 0..FAT_COUNT {
            self.disk.seek(SeekFrom::Start(self.geometry.fat_offset(copy)))?;
            let mut out = BufWriter::with_capacity(WRITE_BUFFER, &mut self.disk);
            out.write_all(&fat_bytes)?;
            io::copy(&mut io::repeat(0).take(fat_length - fat_bytes.len() as u64), &mut out)?;
            out.flush()?;
        }

        let sector = u64::from(self.geometry.bytes_per_sector);
        let reserved = vec![0u8; (u64::from(self.geometry.reserved_sectors) * sector) as usize];
        self.disk.seek(SeekFrom::Start(0))?;
        self.disk.write_all(&reserved)?;
        let boot = self.geometry.boot_sector(self.volume_id, &self.label, self.hidden_sectors);
        let free = self.geometry.clusters + 2 - self.next_free;
        let info = self.geometry.fs_info(free, self.next_free);
        let mut signature = vec![0u8; sector as usize];
        signature[510] = 0x55;
        signature[511] = 0xaa;
        // Bootsektor, FSInfo und dritter Sektor, dazu die Sicherungskopie ab Sektor 6.
        let mut record = [boot, info, signature].concat();
        for (offset, data) in &self.boot_record {
            record[*offset..*offset + data.len()].copy_from_slice(data);
        }
        for base in [0, 6] {
            self.disk.seek(SeekFrom::Start(base * sector))?;
            self.disk.write_all(&record)?;
        }
        self.disk.flush()?;
        Ok(())
    }
}

impl<D: Write + Seek> TreeWriter for Fat32Writer<'_, D> {
    fn create_dir(&mut self, path: &[String]) -> Result<()> {
        if self.directories.contains_key(path) {
            return Ok(());
        }
        let cluster = self.allocate(1)?;
        self.add_entry(path, ATTR_DIRECTORY, cluster, 0)?;
        let parent = self.directories.get(&path[..path.len() - 1]).map_or(0, |d| d.cluster);
        // ".." zeigt bei Verzeichnissen direkt unter der Wurzel auf Cluster 0.
        let parent = if parent == ROOT_CLUSTER { 0 } else { parent };
        let mut dot = *b"           ";
        dot[0] = b'.';
        let mut dot_dot = dot;
        dot_dot[1] = b'.';
        let entries = vec![
            short_entry(&dot, ATTR_DIRECTORY, 0, cluster, 0, self.time),
            short_entry(&dot_dot, ATTR_DIRECTORY, 0, parent, 0, self.time),
        ];
        self.directories.insert(
            path.to_vec(),
            Directory { cluster, entries, short_names: HashSet::new(), long_names: HashSet::new() },
        );
        Ok(())
    }

    fn write_file(&mut self, path: &[String], size: u64, fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>) -> Result<()> {
        self.write_file_with_attributes(path, size, ATTR_ARCHIVE, fill).map(|_| ())
    }
}

impl<D: Write + Seek> Fat32Writer<'_, D> {
    /// Lays boot loader code over the first three sectors (boot sector,
    /// FSInfo, third sector), as (byte offset, data) pairs. The caller keeps
    /// the file system parameters free. Used for SYSLINUX and FreeDOS, both
    /// expect 512-byte sectors.
    pub fn set_boot_record(&mut self, patches: Vec<(usize, Vec<u8>)>) -> Result<()> {
        let size = 3 * self.geometry.bytes_per_sector as usize;
        if self.geometry.bytes_per_sector != 512 || patches.iter().any(|(offset, data)| offset + data.len() > size) {
            return Err(Error::Unsupported("boot code needs a drive with 512-byte sectors".into()));
        }
        self.boot_record = patches;
        Ok(())
    }

    /// Overwrites data of a file written before, at its byte offset inside
    /// the file system. SYSLINUX needs this: ldlinux.sys has to contain its
    /// own position, which is only known once the file has a place.
    pub fn rewrite(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        self.disk.seek(SeekFrom::Start(offset))?;
        self.disk.write_all(data)?;
        Ok(())
    }

    /// Like `write_file`, with explicit attributes. Returns the byte offset
    /// of the file inside the file system; files are always contiguous.
    pub fn write_file_with_attributes(
        &mut self,
        path: &[String],
        size: u64,
        attributes: u8,
        fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>,
    ) -> Result<u64> {
        if size > MAX_FILE_SIZE {
            return Err(Error::Unsupported(format!("{} is larger than 4 GB and does not fit on FAT32", path.join("/"))));
        }
        let clusters = self.clusters_for(size);
        let first = if clusters == 0 { 0 } else { self.allocate(clusters)? };
        self.add_entry(path, attributes, first, size as u32)?;
        if clusters == 0 {
            return Ok(0);
        }
        self.disk.seek(SeekFrom::Start(self.geometry.cluster_offset(first)))?;
        let mut limited = LimitedWriter { inner: BufWriter::with_capacity(WRITE_BUFFER, &mut self.disk), remaining: size };
        fill(&mut limited)?;
        limited.inner.flush()?;
        if limited.remaining != 0 {
            return Err(Error::FileSystem(format!("{} is shorter than announced", path.join("/"))));
        }
        Ok(self.geometry.cluster_offset(first))
    }
}

/// Refuses to write more than announced, so no file overwrites its neighbour.
struct LimitedWriter<W> {
    inner: W,
    remaining: u64,
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() as u64 > self.remaining {
            return Err(io::Error::other("file is longer than announced"));
        }
        let written = self.inner.write(data)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests;
