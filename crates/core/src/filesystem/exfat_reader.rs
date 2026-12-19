// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads exFAT volumes, to verify what was written. It checks the boot
//! checksum and the checksum of every entry set on the way, so damaged
//! metadata is noticed and not only damaged file contents. Independent
//! checks of the writer run in the tests with fsck.exfat from exfatprogs.

use std::io::{self, Read, Seek, SeekFrom};

use super::PartitionSlice;
use super::exfat::{FLAG_NO_FAT_CHAIN, TYPE_FILE, TYPE_LABEL, TYPE_NAME, TYPE_STREAM, set_checksum, upcase};
use crate::{Error, Result};

const ENTRY_SIZE: usize = 32;
const ATTR_DIRECTORY: u16 = 0x10;
const END_OF_CHAIN: u32 = 0xffff_ffff;

/// One file or directory as its entry set describes it.
#[derive(Debug, Clone)]
struct Item {
    name: String,
    directory: bool,
    first_cluster: u32,
    size: u64,
    contiguous: bool,
}

pub struct ExfatReader<'a, D: Read + Seek> {
    slice: PartitionSlice<'a, D>,
    sector_bytes: u64,
    cluster_bytes: u64,
    heap_offset: u64,
    cluster_count: u32,
    root_cluster: u32,
    fat: Vec<u32>,
}

impl<'a, D: Read + Seek> ExfatReader<'a, D> {
    pub fn open(mut slice: PartitionSlice<'a, D>) -> Result<Self> {
        let mut boot = [0u8; 512];
        slice.seek(SeekFrom::Start(0))?;
        slice.read_exact(&mut boot)?;
        if &boot[3..11] != b"EXFAT   " {
            return Err(Error::FileSystem("no exFAT boot sector".into()));
        }
        let field = |offset: usize| u32::from_le_bytes(boot[offset..offset + 4].try_into().unwrap_or_default());
        let sector_bytes = 1u64 << boot[108];
        let cluster_bytes = sector_bytes << boot[109];
        let mut region = vec![0u8; 12 * sector_bytes as usize];
        slice.seek(SeekFrom::Start(0))?;
        slice.read_exact(&mut region)?;
        let checksum = super::exfat::boot_checksum(&region[..11 * sector_bytes as usize]);
        if region[11 * sector_bytes as usize..].chunks(4).any(|chunk| chunk != checksum.to_le_bytes()) {
            return Err(Error::FileSystem("the exFAT boot checksum does not match".into()));
        }
        let cluster_count = field(92);
        let mut fat_bytes = vec![0u8; (u64::from(cluster_count) + 2) as usize * 4];
        slice.seek(SeekFrom::Start(u64::from(field(80)) * sector_bytes))?;
        slice.read_exact(&mut fat_bytes)?;
        let fat = fat_bytes.chunks_exact(4).map(|e| u32::from_le_bytes(e.try_into().unwrap_or_default())).collect();
        Ok(Self {
            slice,
            sector_bytes,
            cluster_bytes,
            heap_offset: u64::from(field(88)) * sector_bytes,
            cluster_count,
            root_cluster: field(96),
            fat,
        })
    }

    pub fn sector_bytes(&self) -> u64 {
        self.sector_bytes
    }

    fn cluster_offset(&self, cluster: u32) -> u64 {
        self.heap_offset + u64::from(cluster - 2) * self.cluster_bytes
    }

    /// Byte ranges of a chain, merged where clusters follow each other.
    fn runs(&self, first: u32, length: Option<u64>, contiguous: bool) -> Result<Vec<(u64, u64)>> {
        let valid = |cluster: u32| cluster >= 2 && cluster < self.cluster_count + 2;
        let mut runs: Vec<(u64, u64)> = Vec::new();
        if first == 0 {
            return Ok(runs);
        }
        if contiguous {
            let length = length.unwrap_or(self.cluster_bytes);
            if !valid(first) {
                return Err(Error::FileSystem(format!("invalid cluster {first}")));
            }
            return Ok(vec![(self.cluster_offset(first), length.div_ceil(self.cluster_bytes) * self.cluster_bytes)]);
        }
        let mut cluster = first;
        let mut steps = 0u64;
        loop {
            if !valid(cluster) || steps > u64::from(self.cluster_count) {
                return Err(Error::FileSystem(format!("broken cluster chain at {cluster}")));
            }
            let offset = self.cluster_offset(cluster);
            match runs.last_mut() {
                Some((start, size)) if *start + *size == offset => *size += self.cluster_bytes,
                _ => runs.push((offset, self.cluster_bytes)),
            }
            steps += 1;
            if length.is_some_and(|l| steps * self.cluster_bytes >= l) {
                break;
            }
            cluster = self.fat[cluster as usize];
            if cluster == END_OF_CHAIN {
                break;
            }
        }
        Ok(runs)
    }

    fn read_runs(&mut self, runs: &[(u64, u64)]) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        for (offset, size) in runs {
            self.slice.seek(SeekFrom::Start(*offset))?;
            let start = data.len();
            data.resize(start + *size as usize, 0);
            self.slice.read_exact(&mut data[start..])?;
        }
        Ok(data)
    }

    /// Raw entries of a directory; `None` stands for the root directory.
    fn directory_data(&mut self, item: Option<&Item>) -> Result<Vec<u8>> {
        let runs = match item {
            Some(item) => self.runs(item.first_cluster, Some(item.size), item.contiguous)?,
            None => self.runs(self.root_cluster, None, false)?,
        };
        self.read_runs(&runs)
    }

    /// Entry sets of a directory, each checked against its set checksum.
    fn items(&mut self, item: Option<&Item>) -> Result<(Vec<Item>, Option<String>)> {
        let data = self.directory_data(item)?;
        let entries: Vec<&[u8]> = data.chunks_exact(ENTRY_SIZE).collect();
        let mut items = Vec::new();
        let mut label = None;
        let mut index = 0;
        while index < entries.len() {
            let entry = entries[index];
            match entry[0] {
                0 => break,
                TYPE_LABEL => {
                    let units: Vec<u16> =
                        entry[2..2 + 2 * usize::from(entry[1].min(11))].chunks_exact(2).map(|u| u16::from_le_bytes([u[0], u[1]])).collect();
                    label = Some(String::from_utf16_lossy(&units));
                }
                TYPE_FILE => {
                    let count = usize::from(entry[1]) + 1;
                    let set = entries.get(index..index + count).ok_or_else(|| Error::FileSystem("entry set cut off".into()))?.concat();
                    if set_checksum(&set) != u16::from_le_bytes([set[2], set[3]]) {
                        return Err(Error::FileSystem("an exFAT entry set has a wrong checksum".into()));
                    }
                    items.push(parse_set(&set)?);
                    index += count;
                    continue;
                }
                _ => {}
            }
            index += 1;
        }
        Ok((items, label))
    }

    fn find(&mut self, path: &[String]) -> Result<Option<Item>> {
        let mut current: Option<Item> = None;
        for component in path {
            let wanted: Vec<u16> = super::fat32_file_name(component).encode_utf16().map(upcase::upcase_unit).collect();
            let (items, _) = self.items(current.as_ref())?;
            let found = items
                .into_iter()
                .find(|item| item.name.encode_utf16().map(upcase::upcase_unit).eq(wanted.iter().copied()))
                .ok_or_else(|| Error::FileSystem(format!("{} not found", path.join("/"))))?;
            current = Some(found);
        }
        Ok(current)
    }

    pub fn volume_label(&mut self) -> Result<String> {
        Ok(self.items(None)?.1.unwrap_or_default())
    }

    /// Names in a directory, for tests and diagnostics.
    pub fn list(&mut self, path: &[String]) -> Result<Vec<String>> {
        let directory = self.find(path)?;
        if directory.as_ref().is_some_and(|d| !d.directory) {
            return Err(Error::FileSystem(format!("{} is no directory", path.join("/"))));
        }
        Ok(self.items(directory.as_ref())?.0.into_iter().map(|item| item.name).collect())
    }

    /// Lets `compare` read the stored contents of a file.
    pub fn read_file(&mut self, path: &[String], compare: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()> {
        let item = self.find(path)?.filter(|item| !item.directory).ok_or_else(|| Error::FileSystem(format!("{} is no file", path.join("/"))))?;
        let runs = self.runs(item.first_cluster, Some(item.size), item.contiguous)?;
        let mut reader = RunReader { slice: &mut self.slice, runs, run: 0, position: 0, remaining: item.size };
        compare(&mut reader)
    }
}

fn parse_set(set: &[u8]) -> Result<Item> {
    let stream = set.get(ENTRY_SIZE..2 * ENTRY_SIZE).filter(|s| s[0] == TYPE_STREAM).ok_or_else(|| Error::FileSystem("stream extension missing".into()))?;
    let name_length = usize::from(stream[3]);
    let units: Vec<u16> = set[2 * ENTRY_SIZE..]
        .chunks_exact(ENTRY_SIZE)
        .filter(|entry| entry[0] == TYPE_NAME)
        .flat_map(|entry| entry[2..].chunks_exact(2).map(|u| u16::from_le_bytes([u[0], u[1]])).collect::<Vec<_>>())
        .take(name_length)
        .collect();
    if units.len() != name_length {
        return Err(Error::FileSystem("file name entries missing".into()));
    }
    let attributes = u16::from_le_bytes([set[4], set[5]]);
    Ok(Item {
        name: String::from_utf16_lossy(&units),
        directory: attributes & ATTR_DIRECTORY != 0,
        first_cluster: u32::from_le_bytes(stream[20..24].try_into().unwrap_or_default()),
        size: u64::from_le_bytes(stream[24..32].try_into().unwrap_or_default()),
        contiguous: stream[1] & FLAG_NO_FAT_CHAIN != 0,
    })
}

/// Reads the contents of a file over its cluster runs.
struct RunReader<'r, 'a, D> {
    slice: &'r mut PartitionSlice<'a, D>,
    runs: Vec<(u64, u64)>,
    run: usize,
    position: u64,
    remaining: u64,
}

impl<D: Read + Seek> Read for RunReader<'_, '_, D> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 || self.run >= self.runs.len() {
            return Ok(0);
        }
        let (start, size) = self.runs[self.run];
        let wanted = (buffer.len() as u64).min(size - self.position).min(self.remaining) as usize;
        self.slice.seek(SeekFrom::Start(start + self.position))?;
        let read = self.slice.read(&mut buffer[..wanted])?;
        self.position += read as u64;
        self.remaining -= read as u64;
        if self.position == size {
            self.run += 1;
            self.position = 0;
        }
        Ok(read)
    }
}

impl<D: Read + Seek> super::TreeReader for ExfatReader<'_, D> {
    fn read_file(&mut self, path: &[String], compare: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()> {
        ExfatReader::read_file(self, path, compare)
    }
}
