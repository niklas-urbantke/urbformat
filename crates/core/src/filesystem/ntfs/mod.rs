// SPDX-License-Identifier: GPL-3.0-or-later
//! NTFS writer for freshly formatted volumes, in one pass like the FAT32
//! writer: file data goes to the drive in the order the files arrive, each
//! file in one contiguous run. At the end the metadata follows the data:
//! MFT, directory indexes, $LogFile, $Bitmap and the other system files.
//!
//! The system files are built the way mkntfs (ntfs-3g) builds them, their
//! fixed contents (security descriptors, $AttrDef, $UpCase, the $Quota and
//! $Extend indexes) are taken from a volume mkntfs created, see
//! docs/THIRD_PARTY.md. Supported: 512-byte sectors, 4 KiB clusters,
//! 1 KiB MFT records, NTFS 3.1.

mod index;
mod record;
mod security;
pub(super) mod upcase;

use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};

use index::{BuiltIndex, COLLATION_FILE_NAME};
use record::{
    AT_BITMAP, AT_DATA, AT_FILE_NAME, AT_INDEX_ALLOCATION, AT_INDEX_ROOT, AT_SECURITY_DESCRIPTOR, AT_STANDARD_INFORMATION,
    AT_VOLUME_INFORMATION, AT_VOLUME_NAME, Attribute, RECORD_IN_USE, RECORD_IS_4, RECORD_IS_DIRECTORY, RECORD_IS_VIEW_INDEX,
    RECORD_SIZE, Record, Run, Value,
};

use super::TreeWriter;
use crate::{Error, Result};

const CLUSTER: u64 = 4096;
const SECTORS_PER_CLUSTER: u64 = CLUSTER / 512;
/// $Boot: boot sector and boot loader, the first 8 KiB of the volume.
const BOOT_SIZE: usize = 8192;
const FIRST_USER_RECORD: u32 = 27;
const MIRROR_RECORDS: usize = 4;
/// Below this the system files alone would fill the volume.
const MIN_CLUSTERS: u64 = 4096;
const MAX_LABEL: usize = 32;

const ATTRDEF: &[u8] = include_bytes!("../../../assets/ntfs/attrdef.bin");
const QUOTA_O_ROOT: &[u8] = include_bytes!("../../../assets/ntfs/quota_o_root.bin");
const QUOTA_Q_ROOT: &[u8] = include_bytes!("../../../assets/ntfs/quota_q_root.bin");
const EMPTY_ULONGS_ROOT: &[u8] = include_bytes!("../../../assets/ntfs/empty_ulongs_root.bin");
const EXTEND_I30_ROOT: &[u8] = include_bytes!("../../../assets/ntfs/extend_i30_root.bin");

const FILE_ATTR_HIDDEN: u32 = 0x02;
const FILE_ATTR_SYSTEM: u32 = 0x04;
const FILE_ATTR_ARCHIVE: u32 = 0x20;
const FILE_ATTR_I30_INDEX_PRESENT: u32 = 0x1000_0000;
const FILE_ATTR_VIEW_INDEX_PRESENT: u32 = 0x2000_0000;
const SYSTEM_FILE: u32 = FILE_ATTR_HIDDEN | FILE_ATTR_SYSTEM;

const NAMESPACE_WIN32: u8 = 1;
const NAMESPACE_WIN32_AND_DOS: u8 = 3;

/// File reference: record number with the sequence number in the top 16 bits.
fn reference(record: u32, sequence: u16) -> u64 {
    u64::from(record) | (u64::from(sequence) << 48)
}

/// Sequence numbers as mkntfs sets them: record number for system files, 1 otherwise.
fn sequence(record: u32) -> u16 {
    if record == 0 || record >= 24 { 1 } else { record as u16 }
}

/// Sort key of an index entry, see `upcase::collation_key`.
type CollationKey = (Vec<u16>, Vec<u16>);

const ROOT_REFERENCE: u64 = 5 | (5 << 48);

/// NTFS time: 100 ns steps since 1601-01-01.
fn now() -> u64 {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (unix.as_secs() + 11_644_473_600) * 10_000_000 + u64::from(unix.subsec_nanos() / 100)
}

/// Names that are valid DOS names as they are count for both namespaces.
fn is_dos_name(name: &str) -> bool {
    let valid = |part: &str, max: usize| {
        !part.is_empty()
            && part.len() <= max
            && part.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || "!#$%&'()-@^_`{}~".contains(c))
    };
    match name.split_once('.') {
        Some((base, extension)) => valid(base, 8) && valid(extension, 3),
        None => valid(name, 8),
    }
}

fn standard_information(time: u64, attributes: u32, security_id: Option<u32>) -> Vec<u8> {
    let mut out = vec![0u8; if security_id.is_some() { 72 } else { 48 }];
    for slot in 0..4 {
        out[8 * slot..8 * slot + 8].copy_from_slice(&time.to_le_bytes());
    }
    out[0x20..0x24].copy_from_slice(&attributes.to_le_bytes());
    if let Some(id) = security_id {
        out[0x34..0x38].copy_from_slice(&id.to_le_bytes());
    }
    out
}

struct FileName<'a> {
    parent: u64,
    name: &'a [u16],
    allocated: u64,
    size: u64,
    attributes: u32,
    namespace: u8,
}

fn file_name_value(file: &FileName<'_>, time: u64) -> Vec<u8> {
    let mut out = vec![0u8; 0x42 + 2 * file.name.len()];
    out[0..8].copy_from_slice(&file.parent.to_le_bytes());
    for slot in 1..5 {
        out[8 * slot..8 * slot + 8].copy_from_slice(&time.to_le_bytes());
    }
    out[0x28..0x30].copy_from_slice(&file.allocated.to_le_bytes());
    out[0x30..0x38].copy_from_slice(&file.size.to_le_bytes());
    out[0x38..0x3c].copy_from_slice(&file.attributes.to_le_bytes());
    out[0x40] = file.name.len() as u8;
    out[0x41] = file.namespace;
    for (index, unit) in file.name.iter().enumerate() {
        out[0x42 + 2 * index..0x44 + 2 * index].copy_from_slice(&unit.to_le_bytes());
    }
    out
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

struct Node {
    name: String,
    /// Index of the parent in `nodes`, `None` for the root directory.
    parent: Option<usize>,
    is_dir: bool,
    size: u64,
    start: u64,
    clusters: u64,
    children: Vec<usize>,
}

impl Node {
    fn record(index: usize) -> u32 {
        FIRST_USER_RECORD + index as u32
    }
}

/// A system file as it appears in the root directory.
struct SystemEntry {
    record: u32,
    name: &'static str,
    allocated: u64,
    size: u64,
    attributes: u32,
}

/// Where the metadata ends up, decided in `finish`.
struct Layout {
    records: u32,
    mft: u64,
    mft_clusters: u64,
    mft_bitmap: u64,
    mft_bitmap_size: u64,
    mirror: u64,
    logfile: u64,
    logfile_size: u64,
    attrdef: u64,
    root_sd: u64,
    bitmap: u64,
    bitmap_size: u64,
    sds: u64,
    sds_size: u64,
    upcase: u64,
}

pub struct NtfsWriter<'a, D: Write + Seek> {
    disk: &'a mut D,
    partition_sectors: u64,
    clusters: u64,
    hidden_sectors: u32,
    label: String,
    time: u64,
    next_cluster: u64,
    nodes: Vec<Node>,
    root_children: Vec<usize>,
    /// Upper-case path to node index, for finding parents.
    lookup: HashMap<String, usize>,
    boot_record: Vec<(usize, Vec<u8>)>,
}

impl<'a, D: Write + Seek> NtfsWriter<'a, D> {
    /// `disk` covers the partition, `size` is its size in bytes.
    pub fn new(disk: &'a mut D, size: u64, sector_size: u32, label: &str, hidden_sectors: u32) -> Result<Self> {
        if sector_size != 512 {
            return Err(Error::Unsupported("NTFS is only written to drives with 512-byte sectors".into()));
        }
        let partition_sectors = size / 512;
        // Der letzte Sektor der Partition trägt die Sicherung des Bootsektors.
        let clusters = (partition_sectors - 1) / SECTORS_PER_CLUSTER;
        if clusters < MIN_CLUSTERS {
            return Err(Error::Unsupported("partition too small for NTFS".into()));
        }
        Ok(NtfsWriter {
            disk,
            partition_sectors,
            clusters,
            hidden_sectors,
            label: label.chars().take(MAX_LABEL).collect(),
            time: now(),
            next_cluster: BOOT_SIZE as u64 / CLUSTER,
            nodes: Vec::new(),
            root_children: Vec::new(),
            lookup: HashMap::new(),
            boot_record: Vec::new(),
        })
    }

    /// Boot loader code for $Boot as (offset, data) pairs; the BIOS parameter
    /// block (bytes 3 to 0x53) and the signature are set afterwards.
    pub fn set_boot_record(&mut self, patches: Vec<(usize, Vec<u8>)>) -> Result<()> {
        if patches.iter().any(|(offset, data)| offset + data.len() > BOOT_SIZE) {
            return Err(Error::Unsupported("NTFS boot code larger than $Boot".into()));
        }
        self.boot_record = patches;
        Ok(())
    }

    fn key(path: &[String]) -> String {
        path.iter().map(|part| part.to_uppercase()).collect::<Vec<_>>().join("/")
    }

    fn add_node(&mut self, path: &[String], is_dir: bool, size: u64, start: u64, clusters: u64) -> Result<()> {
        let (name, parent_path) = path.split_last().ok_or_else(|| Error::Unsupported("empty path".into()))?;
        let parent = if parent_path.is_empty() {
            None
        } else {
            Some(*self.lookup.get(&Self::key(parent_path)).ok_or_else(|| Error::Unsupported(format!("missing directory {}", parent_path.join("/"))))?)
        };
        let key = Self::key(path);
        if self.lookup.contains_key(&key) {
            return Err(Error::Unsupported(format!("{} exists twice", path.join("/"))));
        }
        let index = self.nodes.len();
        let name = super::fat32_file_name(name);
        if name.encode_utf16().count() > 255 {
            return Err(Error::Unsupported(format!("file name too long: {name}")));
        }
        self.nodes.push(Node { name, parent, is_dir, size, start, clusters, children: Vec::new() });
        match parent {
            Some(parent) => self.nodes[parent].children.push(index),
            None => self.root_children.push(index),
        }
        self.lookup.insert(key, index);
        Ok(())
    }

    fn write_at(&mut self, cluster: u64, data: &[u8]) -> Result<()> {
        self.disk.seek(SeekFrom::Start(cluster * CLUSTER))?;
        self.disk.write_all(data)?;
        Ok(())
    }

    fn allocate(cursor: &mut u64, bytes: u64) -> u64 {
        let start = *cursor;
        *cursor += bytes.div_ceil(CLUSTER).max(1);
        start
    }

    fn logfile_size(&self) -> u64 {
        let volume = self.clusters * CLUSTER;
        let size = match volume {
            v if v < 2 << 20 => 256 << 10,
            v if v < 4_000_000 => 512 << 10,
            v if v <= 200 << 20 => 2 << 20,
            v if v >= 12 << 30 => 64 << 20,
            v => (v / 200) & !(CLUSTER - 1),
        };
        size.max(256 << 10)
    }

    fn system_entries(&self, layout: &Layout) -> Vec<SystemEntry> {
        let clusters_bytes = |size: u64| size.div_ceil(CLUSTER) * CLUSTER;
        let mft_size = u64::from(layout.records) * RECORD_SIZE as u64;
        let upcase = upcase::TABLE.len() as u64;
        let entry = |record, name, allocated, size| SystemEntry { record, name, allocated, size, attributes: SYSTEM_FILE };
        vec![
            entry(0, "$MFT", clusters_bytes(mft_size), mft_size),
            entry(1, "$MFTMirr", CLUSTER, CLUSTER),
            entry(2, "$LogFile", layout.logfile_size, layout.logfile_size),
            entry(3, "$Volume", 0, 0),
            entry(4, "$AttrDef", clusters_bytes(ATTRDEF.len() as u64), ATTRDEF.len() as u64),
            SystemEntry { record: 5, name: ".", allocated: 0, size: 0, attributes: SYSTEM_FILE | FILE_ATTR_I30_INDEX_PRESENT },
            entry(6, "$Bitmap", clusters_bytes(layout.bitmap_size), layout.bitmap_size),
            entry(7, "$Boot", BOOT_SIZE as u64, BOOT_SIZE as u64),
            entry(8, "$BadClus", 0, 0),
            SystemEntry { record: 9, name: "$Secure", allocated: 0, size: 0, attributes: SYSTEM_FILE | FILE_ATTR_VIEW_INDEX_PRESENT },
            entry(10, "$UpCase", upcase, upcase),
            SystemEntry { record: 11, name: "$Extend", allocated: 0, size: 0, attributes: SYSTEM_FILE | FILE_ATTR_I30_INDEX_PRESENT },
        ]
    }

    fn user_file_name<'n>(&self, index: usize, name: &'n [u16]) -> FileName<'n> {
        let node = &self.nodes[index];
        FileName {
            parent: node.parent.map_or(ROOT_REFERENCE, |p| reference(Node::record(p), 1)),
            name,
            allocated: node.clusters * CLUSTER,
            size: if node.is_dir { 0 } else { node.size },
            attributes: if node.is_dir { FILE_ATTR_I30_INDEX_PRESENT } else { FILE_ATTR_ARCHIVE },
            namespace: if is_dos_name(&node.name) { NAMESPACE_WIN32_AND_DOS } else { NAMESPACE_WIN32 },
        }
    }

    /// Index entries of a directory, sorted as Windows expects.
    fn directory_entries(&self, children: &[usize], system: &[SystemEntry]) -> Vec<Vec<u8>> {
        let mut keyed: Vec<(CollationKey, Vec<u8>)> = Vec::new();
        for entry in system {
            let name = units(entry.name);
            let file = FileName {
                parent: ROOT_REFERENCE,
                name: &name,
                allocated: entry.allocated,
                size: entry.size,
                attributes: entry.attributes,
                namespace: NAMESPACE_WIN32_AND_DOS,
            };
            let value = file_name_value(&file, self.time);
            keyed.push((upcase::collation_key(&name), index::file_entry(reference(entry.record, sequence(entry.record)), &value)));
        }
        for &child in children {
            let name = units(&self.nodes[child].name);
            let value = file_name_value(&self.user_file_name(child, &name), self.time);
            keyed.push((upcase::collation_key(&name), index::file_entry(reference(Node::record(child), 1), &value)));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        keyed.into_iter().map(|(_, entry)| entry).collect()
    }

    /// Builds a directory index that fits next to the other attributes of its record.
    fn directory_index(entries: Vec<Vec<u8>>, other_attributes: &[Attribute]) -> BuiltIndex {
        let used: usize = other_attributes.iter().map(Attribute::encoded_size).sum();
        // Kopf des Attributs mit Namen „$I30“ sowie Wurzel- und Indexkopf.
        let budget = Record::CAPACITY - used - 0x20 - 0x20;
        let mut reserve = 0x58 + 0x30;
        loop {
            let built = index::build(0x30, COLLATION_FILE_NAME, entries.clone(), budget, budget - reserve);
            let bitmap = 0x20 + built.bitmap().len();
            if built.blocks.is_empty() || 0x58 + bitmap <= reserve {
                return built;
            }
            reserve = 0x58 + bitmap;
        }
    }

    fn index_attributes(built: &BuiltIndex, lcn: u64) -> Vec<Attribute> {
        let mut attributes = vec![Attribute::resident(AT_INDEX_ROOT, "$I30", built.root.clone())];
        if !built.blocks.is_empty() {
            let clusters = built.blocks.len() as u64;
            attributes.push(Attribute::non_resident(AT_INDEX_ALLOCATION, "$I30", Value::extent(lcn, clusters, clusters * CLUSTER, CLUSTER)));
            attributes.push(Attribute::resident(AT_BITMAP, "$I30", built.bitmap()));
        }
        attributes
    }

    fn file_name_attribute(&self, file: &FileName<'_>) -> Attribute {
        Attribute { kind: AT_FILE_NAME, name: "", value: Value::Resident(file_name_value(file, self.time)), indexed: true }
    }

    fn system_file_name(&self, entry: &SystemEntry, parent: u64) -> Attribute {
        let name = units(entry.name);
        self.file_name_attribute(&FileName {
            parent,
            name: &name,
            allocated: entry.allocated,
            size: entry.size,
            attributes: entry.attributes,
            namespace: NAMESPACE_WIN32_AND_DOS,
        })
    }

    /// Writes all metadata. Must be called after the last file.
    pub fn finish(mut self) -> Result<()> {
        let records = FIRST_USER_RECORD + self.nodes.len() as u32;
        let mut cursor = self.next_cluster;
        let mft_size = u64::from(records) * RECORD_SIZE as u64;
        let mft = Self::allocate(&mut cursor, mft_size);
        let mft_clusters = mft_size.div_ceil(CLUSTER);
        let mft_bitmap_size = u64::from(records).div_ceil(64) * 8;
        let mft_bitmap = Self::allocate(&mut cursor, mft_bitmap_size);
        let mirror = Self::allocate(&mut cursor, CLUSTER);
        let logfile_size = self.logfile_size();
        let logfile = Self::allocate(&mut cursor, logfile_size);
        let attrdef = Self::allocate(&mut cursor, ATTRDEF.len() as u64);
        let root_sd = Self::allocate(&mut cursor, security::ROOT_SD.len() as u64);
        let secure = security::secure();
        let sds = Self::allocate(&mut cursor, secure.sds.len() as u64);
        let upcase_lcn = Self::allocate(&mut cursor, upcase::TABLE.len() as u64);
        let bitmap_size = self.clusters.div_ceil(64) * 8;
        let mut layout = Layout {
            records,
            mft,
            mft_clusters,
            mft_bitmap,
            mft_bitmap_size,
            mirror,
            logfile,
            logfile_size,
            attrdef,
            root_sd,
            bitmap: 0,
            bitmap_size,
            sds,
            sds_size: secure.sds.len() as u64,
            upcase: upcase_lcn,
        };

        // Verzeichnisindexe bauen und ihre Blöcke unterbringen.
        let system = self.system_entries(&layout);
        let root_others = self.root_attributes(&system[5], &layout);
        let root_index = Self::directory_index(self.directory_entries(&self.root_children, &system), &root_others);
        let root_index_lcn = Self::allocate(&mut cursor, root_index.blocks.len() as u64 * CLUSTER);
        let mut directory_indexes = Vec::new();
        for index in 0..self.nodes.len() {
            if self.nodes[index].is_dir {
                let others = self.user_base_attributes(index);
                let built = Self::directory_index(self.directory_entries(&self.nodes[index].children, &[]), &others);
                let lcn = Self::allocate(&mut cursor, built.blocks.len() as u64 * CLUSTER);
                directory_indexes.push((index, built, lcn));
            }
        }
        layout.bitmap = Self::allocate(&mut cursor, bitmap_size);
        if cursor > self.clusters {
            return Err(Error::Unsupported("the files do not fit onto the NTFS volume".into()));
        }

        // MFT-Datensätze.
        let mut mft_data = Vec::with_capacity(mft_size as usize);
        for record in self.system_records(&layout, &system, &root_index, root_index_lcn, &secure)? {
            mft_data.extend(record.encode()?);
        }
        let mut indexes = directory_indexes.iter().peekable();
        for index in 0..self.nodes.len() {
            let mut attributes = self.user_base_attributes(index);
            let mut flags = RECORD_IN_USE;
            if let Some((_, built, lcn)) = indexes.next_if(|(i, _, _)| *i == index) {
                attributes.extend(Self::index_attributes(built, *lcn));
                flags |= RECORD_IS_DIRECTORY;
            } else {
                let node = &self.nodes[index];
                attributes.push(match node.clusters {
                    0 => Attribute::resident(AT_DATA, "", Vec::new()),
                    clusters => Attribute::non_resident(AT_DATA, "", Value::extent(node.start, clusters, node.size, CLUSTER)),
                });
            }
            let record = Record { number: Node::record(index), sequence: 1, flags, links: 1, attributes };
            mft_data.extend(record.encode()?);
        }

        let mut mft_bitmap_data = vec![0u8; mft_bitmap_size as usize];
        for number in (0..16).chain(24..records) {
            mft_bitmap_data[number as usize / 8] |= 1 << (number % 8);
        }
        // Alles von Cluster 0 bis zum Ende der Metadaten ist belegt, der Rest frei.
        let mut bitmap = vec![0u8; bitmap_size as usize];
        for byte in bitmap.iter_mut().take((cursor / 8) as usize) {
            *byte = 0xff;
        }
        if cursor % 8 != 0 {
            bitmap[(cursor / 8) as usize] = (1u8 << (cursor % 8)) - 1;
        }

        self.write_at(layout.mft, &mft_data)?;
        self.write_at(layout.mft_bitmap, &mft_bitmap_data)?;
        let mirror_data = mft_data[..MIRROR_RECORDS * RECORD_SIZE].to_vec();
        self.write_at(layout.mirror, &mirror_data)?;
        let chunk = vec![0xffu8; 1 << 20];
        self.disk.seek(SeekFrom::Start(layout.logfile * CLUSTER))?;
        let mut left = layout.logfile_size;
        while left > 0 {
            let length = left.min(chunk.len() as u64) as usize;
            self.disk.write_all(&chunk[..length])?;
            left -= length as u64;
        }
        self.write_at(layout.attrdef, ATTRDEF)?;
        self.write_at(layout.root_sd, security::ROOT_SD)?;
        self.write_at(layout.sds, &secure.sds)?;
        self.write_at(layout.upcase, upcase::TABLE)?;
        self.write_at(root_index_lcn, &root_index.blocks.concat())?;
        for (_, built, lcn) in &directory_indexes {
            self.write_at(*lcn, &built.blocks.concat())?;
        }
        self.write_at(layout.bitmap, &bitmap)?;
        let boot = self.boot_area(&layout);
        self.write_at(0, &boot)?;
        self.disk.seek(SeekFrom::Start((self.partition_sectors - 1) * 512))?;
        self.disk.write_all(&boot[..512])?;
        self.disk.flush()?;
        Ok(())
    }

    /// Attributes of a copied file or directory except data and index.
    fn user_base_attributes(&self, index: usize) -> Vec<Attribute> {
        let node = &self.nodes[index];
        let name = units(&node.name);
        let attributes = if node.is_dir { 0 } else { FILE_ATTR_ARCHIVE };
        vec![
            Attribute::resident(AT_STANDARD_INFORMATION, "", standard_information(self.time, attributes, Some(security::USER_ID))),
            self.file_name_attribute(&self.user_file_name(index, &name)),
        ]
    }

    fn root_attributes(&self, root: &SystemEntry, layout: &Layout) -> Vec<Attribute> {
        let sd_size = security::ROOT_SD.len() as u64;
        vec![
            Attribute::resident(AT_STANDARD_INFORMATION, "", standard_information(self.time, SYSTEM_FILE | FILE_ATTR_ARCHIVE, None)),
            self.system_file_name(root, ROOT_REFERENCE),
            Attribute::non_resident(AT_SECURITY_DESCRIPTOR, "", Value::extent(layout.root_sd, sd_size.div_ceil(CLUSTER), sd_size, CLUSTER)),
        ]
    }

    fn system_records(
        &self,
        layout: &Layout,
        system: &[SystemEntry],
        root_index: &BuiltIndex,
        root_index_lcn: u64,
        secure: &security::Secure,
    ) -> Result<Vec<Record>> {
        let si = |attributes, id| Attribute::resident(AT_STANDARD_INFORMATION, "", standard_information(self.time, attributes, id));
        let name = |record: usize| self.system_file_name(&system[record], ROOT_REFERENCE);
        let extent = |lcn, size: u64| Value::extent(lcn, size.div_ceil(CLUSTER), size, CLUSTER);
        let system_id = Some(security::SYSTEM_ID);
        let index_id = Some(security::SYSTEM_INDEX_ID);
        let mut records: Vec<Record> = Vec::new();
        let mut push = |number: u32, flags: u16, links: u16, attributes: Vec<Attribute>| {
            records.push(Record { number, sequence: sequence(number), flags, links, attributes });
        };

        let mft_size = u64::from(layout.records) * RECORD_SIZE as u64;
        push(0, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, system_id),
            name(0),
            Attribute::non_resident(AT_DATA, "", Value::extent(layout.mft, layout.mft_clusters, mft_size, CLUSTER)),
            Attribute::non_resident(AT_BITMAP, "", extent(layout.mft_bitmap, layout.mft_bitmap_size)),
        ]);
        push(1, RECORD_IN_USE, 1, vec![si(SYSTEM_FILE, system_id), name(1), Attribute::non_resident(AT_DATA, "", extent(layout.mirror, CLUSTER))]);
        push(2, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, system_id),
            name(2),
            Attribute::non_resident(AT_DATA, "", extent(layout.logfile, layout.logfile_size)),
        ]);
        let mut volume_info = vec![0u8; 12];
        volume_info[8] = 3;
        volume_info[9] = 1;
        let label: Vec<u8> = self.label.encode_utf16().flat_map(u16::to_le_bytes).collect();
        push(3, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, None),
            name(3),
            Attribute::resident(AT_SECURITY_DESCRIPTOR, "", security::SYSTEM_SD.to_vec()),
            Attribute::resident(AT_VOLUME_NAME, "", label),
            Attribute::resident(AT_VOLUME_INFORMATION, "", volume_info),
            Attribute::resident(AT_DATA, "", Vec::new()),
        ]);
        push(4, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, None),
            name(4),
            Attribute::resident(AT_SECURITY_DESCRIPTOR, "", security::SYSTEM_SD_READONLY.to_vec()),
            Attribute::non_resident(AT_DATA, "", extent(layout.attrdef, ATTRDEF.len() as u64)),
        ]);
        let mut root = self.root_attributes(&system[5], layout);
        root.extend(Self::index_attributes(root_index, root_index_lcn));
        push(5, RECORD_IN_USE | RECORD_IS_DIRECTORY, 1, root);
        push(6, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, system_id),
            name(6),
            Attribute::non_resident(AT_DATA, "", extent(layout.bitmap, layout.bitmap_size)),
        ]);
        push(7, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, None),
            name(7),
            Attribute::resident(AT_SECURITY_DESCRIPTOR, "", security::SYSTEM_SD_READONLY.to_vec()),
            Attribute::non_resident(AT_DATA, "", extent(0, BOOT_SIZE as u64)),
        ]);
        let volume_bytes = self.clusters * CLUSTER;
        push(8, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, system_id),
            name(8),
            Attribute::resident(AT_DATA, "", Vec::new()),
            Attribute::non_resident(AT_DATA, "$Bad", Value::NonResident {
                runs: vec![Run { lcn: None, length: self.clusters }],
                allocated: volume_bytes,
                size: volume_bytes,
                initialized: 0,
            }),
        ]);
        let view = SYSTEM_FILE | FILE_ATTR_VIEW_INDEX_PRESENT;
        push(9, RECORD_IN_USE | RECORD_IS_VIEW_INDEX, 1, vec![
            si(view, index_id),
            name(9),
            Attribute::non_resident(AT_DATA, "$SDS", extent(layout.sds, layout.sds_size)),
            Attribute::resident(AT_INDEX_ROOT, "$SDH", secure.sdh_root.clone()),
            Attribute::resident(AT_INDEX_ROOT, "$SII", secure.sii_root.clone()),
        ]);
        push(10, RECORD_IN_USE, 1, vec![
            si(SYSTEM_FILE, system_id),
            name(10),
            Attribute::non_resident(AT_DATA, "", extent(layout.upcase, upcase::TABLE.len() as u64)),
            Attribute::resident(AT_DATA, "$Info", upcase::INFO.to_vec()),
        ]);
        push(11, RECORD_IN_USE | RECORD_IS_DIRECTORY, 1, vec![
            si(SYSTEM_FILE, index_id),
            name(11),
            Attribute::resident(AT_INDEX_ROOT, "$I30", EXTEND_I30_ROOT.to_vec()),
        ]);
        for number in 12..16 {
            push(number, RECORD_IN_USE, 0, vec![
                si(SYSTEM_FILE, None),
                Attribute::resident(AT_SECURITY_DESCRIPTOR, "", security::SYSTEM_SD.to_vec()),
                Attribute::resident(AT_DATA, "", Vec::new()),
            ]);
        }
        for number in 16..24 {
            push(number, 0, 0, vec![si(SYSTEM_FILE, None)]);
        }
        // $Quota, $ObjId und $Reparse liegen in $Extend.
        let extend = reference(11, 11);
        let extend_file = SYSTEM_FILE | FILE_ATTR_ARCHIVE | FILE_ATTR_VIEW_INDEX_PRESENT;
        let in_extend = |file: &'static str| {
            let name = units(file);
            self.file_name_attribute(&FileName { parent: extend, name: &name, allocated: 0, size: 0, attributes: extend_file, namespace: NAMESPACE_WIN32_AND_DOS })
        };
        let extend_flags = RECORD_IN_USE | RECORD_IS_4 | RECORD_IS_VIEW_INDEX;
        push(24, extend_flags, 1, vec![
            si(extend_file, index_id),
            in_extend("$Quota"),
            Attribute::resident(AT_INDEX_ROOT, "$O", QUOTA_O_ROOT.to_vec()),
            Attribute::resident(AT_INDEX_ROOT, "$Q", QUOTA_Q_ROOT.to_vec()),
        ]);
        push(25, extend_flags, 1, vec![si(extend_file, index_id), in_extend("$ObjId"), Attribute::resident(AT_INDEX_ROOT, "$O", EMPTY_ULONGS_ROOT.to_vec())]);
        push(26, extend_flags, 1, vec![si(extend_file, index_id), in_extend("$Reparse"), Attribute::resident(AT_INDEX_ROOT, "$R", EMPTY_ULONGS_ROOT.to_vec())]);
        Ok(records)
    }

    /// $Boot: boot sector with the BIOS parameter block, boot loader code.
    fn boot_area(&self, layout: &Layout) -> Vec<u8> {
        let mut boot = vec![0u8; BOOT_SIZE];
        boot[0..3].copy_from_slice(&[0xeb, 0x52, 0x90]);
        for (offset, data) in &self.boot_record {
            boot[*offset..*offset + data.len()].copy_from_slice(data);
        }
        boot[3..11].copy_from_slice(b"NTFS    ");
        boot[11..0x54].fill(0);
        boot[0x0b..0x0d].copy_from_slice(&512u16.to_le_bytes());
        boot[0x0d] = SECTORS_PER_CLUSTER as u8;
        boot[0x15] = 0xf8;
        boot[0x18..0x1a].copy_from_slice(&63u16.to_le_bytes());
        boot[0x1a..0x1c].copy_from_slice(&255u16.to_le_bytes());
        boot[0x1c..0x20].copy_from_slice(&self.hidden_sectors.to_le_bytes());
        boot[0x24] = 0x80;
        boot[0x26] = 0x80;
        boot[0x28..0x30].copy_from_slice(&(self.partition_sectors - 1).to_le_bytes());
        boot[0x30..0x38].copy_from_slice(&layout.mft.to_le_bytes());
        boot[0x38..0x40].copy_from_slice(&layout.mirror.to_le_bytes());
        // 2^10 = 1024 Bytes je MFT-Datensatz, ein Cluster je Indexblock.
        boot[0x40] = (-10i8) as u8;
        boot[0x44] = 1;
        let serial = self.time ^ (self.time >> 21).rotate_left(32) ^ u64::from(self.hidden_sectors);
        boot[0x48..0x50].copy_from_slice(&serial.to_le_bytes());
        boot[0x1fe] = 0x55;
        boot[0x1ff] = 0xaa;
        boot
    }
}

impl<D: Write + Seek> TreeWriter for NtfsWriter<'_, D> {
    fn create_dir(&mut self, path: &[String]) -> Result<()> {
        self.add_node(path, true, 0, 0, 0)
    }

    fn write_file(&mut self, path: &[String], size: u64, fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>) -> Result<()> {
        let clusters = size.div_ceil(CLUSTER);
        let start = self.next_cluster;
        if start + clusters > self.clusters {
            return Err(Error::Unsupported("the files do not fit onto the NTFS volume".into()));
        }
        self.disk.seek(SeekFrom::Start(start * CLUSTER))?;
        let mut counter = CountingWriter { inner: &mut *self.disk, written: 0, limit: size };
        fill(&mut counter)?;
        if counter.written != size {
            return Err(Error::Unsupported(format!("{} delivered {} instead of {size} bytes", path.join("/"), counter.written)));
        }
        self.next_cluster += clusters;
        self.add_node(path, false, size, start, clusters)
    }
}

/// Refuses to write past the announced file size.
struct CountingWriter<'w, W: Write> {
    inner: &'w mut W,
    written: u64,
    limit: u64,
}

impl<W: Write> Write for CountingWriter<'_, W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.written + data.len() as u64 > self.limit {
            return Err(std::io::Error::other("file larger than announced"));
        }
        let written = self.inner.write(data)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests;
