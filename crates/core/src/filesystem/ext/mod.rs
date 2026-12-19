// SPDX-License-Identifier: GPL-3.0-or-later
//! Creates an ext2, ext3 or ext4 file system, optionally with a few small
//! files in the root, as Linux live systems need it for persistence (Ubuntu:
//! label casper-rw, Debian: label persistence with persistence.conf) and as
//! formatting offers it. Layout and defaults follow mke2fs from e2fsprogs;
//! the structures are described in the kernel documentation
//! (Documentation/filesystems/ext4/).
//!
//! ext4 gets the feature flags of mke2fs except metadata checksums, 64bit
//! and uninitialised groups. Its few inodes keep block maps instead of
//! extents, which ext4 allows; files written later use extents.
//!
//! Inode tables are zeroed because there is no lazy initialisation without
//! group checksums; at one inode per 16 KiB this is about 1.6 % of the
//! partition.

mod layout;

use std::io::{self, Seek, SeekFrom, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use layout::{BLOCK_SIZE, BLOCKS_PER_GROUP, INODE_SIZE, Layout, journal_blocks};

use crate::{Error, Result};

const SUPERBLOCK_OFFSET: u64 = 1024;
const MAGIC: u16 = 0xef53;
const ROOT_INODE: u32 = 2;
const JOURNAL_INODE: u32 = 8;
const LOST_FOUND_INODE: u32 = 11;
const FIRST_FILE_INODE: u32 = 12;
const DIRECT_BLOCKS: usize = 12;
const POINTERS_PER_BLOCK: u64 = BLOCK_SIZE / 4;
/// The kernel reads at most 16 bytes of the volume name.
const MAX_LABEL_BYTES: usize = 16;

const COMPAT_HAS_JOURNAL: u32 = 0x4;
const COMPAT_EXT_ATTR: u32 = 0x8;
const COMPAT_DIR_INDEX: u32 = 0x20;
const INCOMPAT_FILETYPE: u32 = 0x2;
const INCOMPAT_EXTENTS: u32 = 0x40;
const INCOMPAT_FLEX_BG: u32 = 0x200;
const RO_COMPAT_SPARSE_SUPER: u32 = 0x1;
const RO_COMPAT_LARGE_FILE: u32 = 0x2;
const RO_COMPAT_HUGE_FILE: u32 = 0x8;
const RO_COMPAT_DIR_NLINK: u32 = 0x20;
const RO_COMPAT_EXTRA_ISIZE: u32 = 0x40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtVersion {
    Ext2,
    Ext3,
    Ext4,
}

impl ExtVersion {
    fn has_journal(self) -> bool {
        self != ExtVersion::Ext2
    }

    /// Compatible, incompatible and read-only compatible feature flags.
    fn features(self) -> (u32, u32, u32) {
        let compat = COMPAT_EXT_ATTR | COMPAT_DIR_INDEX | if self.has_journal() { COMPAT_HAS_JOURNAL } else { 0 };
        let incompat = INCOMPAT_FILETYPE | if self == ExtVersion::Ext4 { INCOMPAT_EXTENTS | INCOMPAT_FLEX_BG } else { 0 };
        let mut ro_compat = RO_COMPAT_SPARSE_SUPER | RO_COMPAT_LARGE_FILE;
        if self == ExtVersion::Ext4 {
            ro_compat |= RO_COMPAT_HUGE_FILE | RO_COMPAT_DIR_NLINK | RO_COMPAT_EXTRA_ISIZE;
        }
        (compat, incompat, ro_compat)
    }
}

const MODE_DIRECTORY: u16 = 0o040000;
const MODE_FILE: u16 = 0o100000;
const TYPE_FILE: u8 = 1;
const TYPE_DIRECTORY: u8 = 2;

const JOURNAL_MAGIC: u32 = 0xc03b_3998;
const JOURNAL_SUPERBLOCK_V2: u32 = 4;

/// Shortens a label to the 16 bytes ext3 stores, on a character boundary.
pub fn ext_label(label: &str) -> String {
    let mut bytes = 0;
    label.trim().chars().take_while(|c| {
        bytes += c.len_utf8();
        bytes <= MAX_LABEL_BYTES
    }).collect()
}

/// One block of data at a fixed place.
struct Block {
    number: u64,
    data: Vec<u8>,
}

/// Allocates the data blocks of group 0 one after the other.
struct Allocator {
    next: u64,
    end: u64,
}

impl Allocator {
    fn take(&mut self) -> Result<u64> {
        if self.next >= self.end {
            return Err(Error::FileSystem("the first block group of the ext partition is full".into()));
        }
        self.next += 1;
        Ok(self.next - 1)
    }
}

/// Block numbers of the journal and its indirect blocks: 12 direct
/// pointers, one indirect block, then a double indirect block.
fn map_journal(allocator: &mut Allocator, count: u64, blocks: &mut Vec<Block>) -> Result<([u32; 15], Vec<u64>, u64)> {
    let mut pointers = [0u32; 15];
    let mut data = Vec::with_capacity(count as usize);
    let mut used = 0u64;
    let mut take = |allocator: &mut Allocator| -> Result<u32> {
        used += 1;
        Ok(allocator.take()? as u32)
    };
    let indirect = |allocator: &mut Allocator, data: &mut Vec<u64>, take: &mut dyn FnMut(&mut Allocator) -> Result<u32>| -> Result<Block> {
        let number = take(allocator)?;
        let mut block = vec![0u8; BLOCK_SIZE as usize];
        for slot in 0..POINTERS_PER_BLOCK as usize {
            if data.len() as u64 == count {
                break;
            }
            let target = take(allocator)?;
            data.push(u64::from(target));
            block[slot * 4..slot * 4 + 4].copy_from_slice(&target.to_le_bytes());
        }
        Ok(Block { number: u64::from(number), data: block })
    };
    for pointer in pointers.iter_mut().take(DIRECT_BLOCKS) {
        if data.len() as u64 == count {
            break;
        }
        *pointer = take(allocator)?;
        data.push(u64::from(*pointer));
    }
    if (data.len() as u64) < count {
        let block = indirect(allocator, &mut data, &mut take)?;
        pointers[DIRECT_BLOCKS] = block.number as u32;
        blocks.push(block);
    }
    if (data.len() as u64) < count {
        let double = take(allocator)?;
        let mut table = vec![0u8; BLOCK_SIZE as usize];
        let mut slot = 0;
        while (data.len() as u64) < count {
            let block = indirect(allocator, &mut data, &mut take)?;
            table[slot * 4..slot * 4 + 4].copy_from_slice(&(block.number as u32).to_le_bytes());
            blocks.push(block);
            slot += 1;
        }
        pointers[DIRECT_BLOCKS + 1] = double;
        blocks.push(Block { number: u64::from(double), data: table });
    }
    Ok((pointers, data, used))
}

struct InodeSpec {
    mode: u16,
    links: u16,
    size: u64,
    /// Blocks of the inode including indirect blocks.
    blocks: u64,
    pointers: [u32; 15],
}

fn inode(spec: &InodeSpec, time: u32) -> Vec<u8> {
    let mut inode = vec![0u8; INODE_SIZE as usize];
    inode[0..2].copy_from_slice(&spec.mode.to_le_bytes());
    inode[4..8].copy_from_slice(&(spec.size as u32).to_le_bytes());
    for field in [8, 12, 16] {
        inode[field..field + 4].copy_from_slice(&time.to_le_bytes());
    }
    inode[26..28].copy_from_slice(&spec.links.to_le_bytes());
    // i_blocks zählt in 512-Byte-Einheiten.
    inode[28..32].copy_from_slice(&((spec.blocks * BLOCK_SIZE / 512) as u32).to_le_bytes());
    for (index, pointer) in spec.pointers.iter().enumerate() {
        inode[40 + index * 4..44 + index * 4].copy_from_slice(&pointer.to_le_bytes());
    }
    inode[108..112].copy_from_slice(&((spec.size >> 32) as u32).to_le_bytes());
    // Erweiterter Bereich großer Inodes, wie mke2fs ihn anlegt, mit Erstellungszeit.
    inode[128..130].copy_from_slice(&32u16.to_le_bytes());
    inode[144..148].copy_from_slice(&time.to_le_bytes());
    inode
}

/// A directory block; the last entry reaches to the end of the block.
fn directory_block(entries: &[(u32, &str, u8)]) -> Vec<u8> {
    let mut block = vec![0u8; BLOCK_SIZE as usize];
    let mut offset = 0;
    for (index, (inode, name, kind)) in entries.iter().enumerate() {
        let length = (8 + name.len()).next_multiple_of(4);
        let record = if index + 1 == entries.len() { BLOCK_SIZE as usize - offset } else { length };
        block[offset..offset + 4].copy_from_slice(&inode.to_le_bytes());
        block[offset + 4..offset + 6].copy_from_slice(&(record as u16).to_le_bytes());
        block[offset + 6] = name.len() as u8;
        block[offset + 7] = *kind;
        block[offset + 8..offset + 8 + name.len()].copy_from_slice(name.as_bytes());
        offset += record;
    }
    block
}

fn journal_superblock(blocks: u64, uuid: &[u8; 16]) -> Vec<u8> {
    let mut block = vec![0u8; BLOCK_SIZE as usize];
    let mut put = |offset: usize, value: u32| block[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    put(0x0, JOURNAL_MAGIC);
    put(0x4, JOURNAL_SUPERBLOCK_V2);
    put(0xc, BLOCK_SIZE as u32);
    put(0x10, blocks as u32);
    put(0x14, 1);
    put(0x18, 1);
    put(0x40, 1);
    block[0x30..0x40].copy_from_slice(uuid);
    block
}

fn set_bit(bitmap: &mut [u8], bit: u64) {
    bitmap[(bit / 8) as usize] |= 1 << (bit % 8);
}

/// Writes the file system onto `disk` from position 0. Files are given as
/// (name, contents) and land in the root directory, each at most one block.
pub fn format_ext<D: Write + Seek>(disk: &mut D, size: u64, label: &str, version: ExtVersion, files: &[(&str, &[u8])]) -> Result<()> {
    if files.iter().any(|(name, data)| data.len() as u64 > BLOCK_SIZE || name.is_empty() || name.len() > 255 || name.contains('/')) {
        return Err(Error::Unsupported("ext: only small files in the root directory are supported".into()));
    }
    let layout = Layout::compute(size)?;
    let first = layout.groups[0];
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
    let uuid = *uuid::Uuid::new_v4().as_bytes();
    let mut allocator = Allocator { next: first.data_start, end: first.start + first.blocks };
    let mut blocks: Vec<Block> = Vec::new();
    let mut inodes: Vec<(u32, Vec<u8>)> = Vec::new();

    let root_block = allocator.take()?;
    let lost_found_block = allocator.take()?;
    let mut root_entries = vec![(ROOT_INODE, ".", TYPE_DIRECTORY), (ROOT_INODE, "..", TYPE_DIRECTORY), (LOST_FOUND_INODE, "lost+found", TYPE_DIRECTORY)];
    for (index, (name, data)) in files.iter().enumerate() {
        let number = FIRST_FILE_INODE + index as u32;
        root_entries.push((number, name, TYPE_FILE));
        let mut pointers = [0u32; 15];
        if !data.is_empty() {
            let block = allocator.take()?;
            pointers[0] = block as u32;
            let mut contents = data.to_vec();
            contents.resize(BLOCK_SIZE as usize, 0);
            blocks.push(Block { number: block, data: contents });
        }
        let spec = InodeSpec { mode: MODE_FILE | 0o644, links: 1, size: data.len() as u64, blocks: u64::from(!data.is_empty()), pointers };
        inodes.push((number, inode(&spec, time)));
    }
    blocks.push(Block { number: root_block, data: directory_block(&root_entries) });
    blocks.push(Block {
        number: lost_found_block,
        data: directory_block(&[(LOST_FOUND_INODE, ".", TYPE_DIRECTORY), (ROOT_INODE, "..", TYPE_DIRECTORY)]),
    });
    let directory = |block: u64, links: u16, mode: u16| {
        let mut pointers = [0u32; 15];
        pointers[0] = block as u32;
        InodeSpec { mode: MODE_DIRECTORY | mode, links, size: BLOCK_SIZE, blocks: 1, pointers }
    };
    inodes.push((ROOT_INODE, inode(&directory(root_block, 3, 0o755), time)));
    inodes.push((LOST_FOUND_INODE, inode(&directory(lost_found_block, 2, 0o700), time)));

    let mut journal_pointers = [0u32; 15];
    let mut journal_size = 0;
    if version.has_journal() {
        let journal_count = journal_blocks(layout.blocks);
        let (pointers, journal_data, journal_used) = map_journal(&mut allocator, journal_count, &mut blocks)?;
        blocks.push(Block { number: journal_data[0], data: journal_superblock(journal_count, &uuid) });
        journal_pointers = pointers;
        journal_size = journal_count * BLOCK_SIZE;
        let journal_spec = InodeSpec { mode: MODE_FILE | 0o600, links: 1, size: journal_size, blocks: journal_used, pointers };
        inodes.push((JOURNAL_INODE, inode(&journal_spec, time)));
    }
    let data_used = allocator.next - first.data_start;

    // Bitmaps und Gruppendeskriptoren
    let used_inodes = FIRST_FILE_INODE - 1 + files.len() as u32;
    let mut descriptors = vec![0u8; (layout.descriptor_blocks * BLOCK_SIZE) as usize];
    let mut free_blocks_total = 0u64;
    let mut free_inodes_total = 0u64;
    let mut bitmaps: Vec<Block> = Vec::new();
    for group in &layout.groups {
        let mut block_bitmap = vec![0u8; BLOCK_SIZE as usize];
        let mut used = group.data_start - group.start;
        if group.number == 0 {
            used += data_used;
        }
        for bit in 0..used {
            set_bit(&mut block_bitmap, bit);
        }
        // Bits jenseits des Dateisystemendes gelten als belegt.
        for bit in group.blocks..BLOCKS_PER_GROUP {
            set_bit(&mut block_bitmap, bit);
        }
        let mut inode_bitmap = vec![0u8; BLOCK_SIZE as usize];
        let group_used_inodes = if group.number == 0 { u64::from(used_inodes) } else { 0 };
        for bit in (0..group_used_inodes).chain(u64::from(layout.inodes_per_group)..BLOCK_SIZE * 8) {
            set_bit(&mut inode_bitmap, bit);
        }
        let free_blocks = group.blocks - used;
        let free_inodes = u64::from(layout.inodes_per_group) - group_used_inodes;
        free_blocks_total += free_blocks;
        free_inodes_total += free_inodes;
        let descriptor = &mut descriptors[group.number as usize * 32..group.number as usize * 32 + 32];
        descriptor[0..4].copy_from_slice(&(group.block_bitmap as u32).to_le_bytes());
        descriptor[4..8].copy_from_slice(&(group.inode_bitmap as u32).to_le_bytes());
        descriptor[8..12].copy_from_slice(&(group.inode_table as u32).to_le_bytes());
        descriptor[12..14].copy_from_slice(&(free_blocks as u16).to_le_bytes());
        descriptor[14..16].copy_from_slice(&(free_inodes as u16).to_le_bytes());
        descriptor[16..18].copy_from_slice(&(if group.number == 0 { 2u16 } else { 0 }).to_le_bytes());
        bitmaps.push(Block { number: group.block_bitmap, data: block_bitmap });
        bitmaps.push(Block { number: group.inode_bitmap, data: inode_bitmap });
    }

    let superblock = |group: u32| {
        let mut sb = vec![0u8; 1024];
        let mut put = |offset: usize, value: u32| sb[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        put(0, layout.inodes() as u32);
        put(4, layout.blocks as u32);
        put(12, free_blocks_total as u32);
        put(16, free_inodes_total as u32);
        put(24, BLOCK_SIZE.trailing_zeros() - 10);
        put(28, BLOCK_SIZE.trailing_zeros() - 10);
        put(32, BLOCKS_PER_GROUP as u32);
        put(36, BLOCKS_PER_GROUP as u32);
        put(40, layout.inodes_per_group);
        put(48, time);
        put(64, time);
        put(76, 1);
        put(84, LOST_FOUND_INODE);
        let (compat, incompat, ro_compat) = version.features();
        put(92, compat);
        put(96, incompat);
        put(100, ro_compat);
        if version.has_journal() {
            put(224, JOURNAL_INODE);
        }
        put(256, 0x000c);
        put(264, time);
        sb[54..56].copy_from_slice(&u16::MAX.to_le_bytes());
        sb[56..58].copy_from_slice(&MAGIC.to_le_bytes());
        sb[58..60].copy_from_slice(&1u16.to_le_bytes());
        sb[60..62].copy_from_slice(&1u16.to_le_bytes());
        sb[88..90].copy_from_slice(&(INODE_SIZE as u16).to_le_bytes());
        sb[90..92].copy_from_slice(&(group as u16).to_le_bytes());
        sb[104..120].copy_from_slice(&uuid);
        let name = ext_label(label);
        sb[120..120 + name.len()].copy_from_slice(name.as_bytes());
        sb[236..252].copy_from_slice(&uuid::Uuid::new_v4().as_bytes()[..]);
        // s_def_hash_version: half_md4 für dir_index
        sb[252] = 1;
        if version.has_journal() {
            // Sicherung der Blockzeiger des Journals, wie mke2fs sie anlegt.
            sb[253] = 1;
            for (index, pointer) in journal_pointers.iter().enumerate() {
                sb[268 + index * 4..272 + index * 4].copy_from_slice(&pointer.to_le_bytes());
            }
            sb[328..332].copy_from_slice(&((journal_size >> 32) as u32).to_le_bytes());
            sb[332..336].copy_from_slice(&(journal_size as u32).to_le_bytes());
        }
        if version == ExtVersion::Ext4 {
            // s_log_groups_per_flex wie mke2fs (16 Gruppen)
            sb[372] = 4;
        }
        sb[348..350].copy_from_slice(&32u16.to_le_bytes());
        sb[350..352].copy_from_slice(&32u16.to_le_bytes());
        sb
    };

    // Metadaten aller Gruppen nullen, dann die Inhalte darüberlegen.
    let zeros = vec![0u8; ((layout.inode_table_blocks + 2) * BLOCK_SIZE) as usize];
    for group in &layout.groups {
        disk.seek(SeekFrom::Start(group.start * BLOCK_SIZE))?;
        if group.has_superblock {
            let mut copy = vec![0u8; ((1 + layout.descriptor_blocks) * BLOCK_SIZE) as usize];
            let offset = if group.number == 0 { SUPERBLOCK_OFFSET as usize } else { 0 };
            copy[offset..offset + 1024].copy_from_slice(&superblock(group.number));
            copy[BLOCK_SIZE as usize..].copy_from_slice(&descriptors);
            disk.write_all(&copy)?;
        }
        disk.seek(SeekFrom::Start(group.block_bitmap * BLOCK_SIZE))?;
        disk.write_all(&zeros)?;
    }
    let mut table = vec![0u8; (layout.inode_table_blocks * BLOCK_SIZE) as usize];
    for (number, data) in &inodes {
        let offset = ((number - 1) as u64 * INODE_SIZE) as usize;
        table[offset..offset + INODE_SIZE as usize].copy_from_slice(data);
    }
    disk.seek(SeekFrom::Start(first.inode_table * BLOCK_SIZE))?;
    disk.write_all(&table)?;
    blocks.extend(bitmaps);
    blocks.sort_by_key(|block| block.number);
    for block in &blocks {
        disk.seek(SeekFrom::Start(block.number * BLOCK_SIZE))?;
        disk.write_all(&block.data)?;
    }
    disk.flush()?;
    Ok(())
}

/// Checks the superblock magic, to verify that the partition was written.
pub fn is_ext<R: io::Read + Seek>(disk: &mut R) -> Result<bool> {
    let mut magic = [0u8; 2];
    disk.seek(SeekFrom::Start(SUPERBLOCK_OFFSET + 56))?;
    disk.read_exact(&mut magic)?;
    Ok(u16::from_le_bytes(magic) == MAGIC)
}

#[cfg(test)]
mod tests;
