// SPDX-License-Identifier: GPL-3.0-or-later
//! Block groups of an ext3 file system: where superblock copies, bitmaps and
//! inode tables lie. Values as mke2fs chooses them by default (4 KiB blocks,
//! one inode per 16 KiB, 256-byte inodes, sparse superblock copies).

use crate::{Error, Result};

pub const BLOCK_SIZE: u64 = 4096;
pub const BLOCKS_PER_GROUP: u64 = BLOCK_SIZE * 8;
pub const INODE_SIZE: u64 = 256;
const BYTES_PER_INODE: u64 = 16 * 1024;
const DESCRIPTOR_SIZE: u64 = 32;
/// mke2fs drops a last group that would hold fewer data blocks than this.
const MIN_LAST_GROUP_DATA: u64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    pub number: u32,
    pub start: u64,
    pub blocks: u64,
    /// Whether this group holds a copy of superblock and descriptors.
    pub has_superblock: bool,
    pub block_bitmap: u64,
    pub inode_bitmap: u64,
    pub inode_table: u64,
    /// First block after the metadata of the group.
    pub data_start: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub blocks: u64,
    pub inodes_per_group: u32,
    pub inode_table_blocks: u64,
    pub descriptor_blocks: u64,
    pub groups: Vec<Group>,
}

/// sparse_super: copies only in groups 0, 1 and powers of 3, 5 and 7.
pub fn has_superblock(group: u32) -> bool {
    let power_of = |base: u32| {
        let mut value = base;
        while value < group {
            value *= base;
        }
        value == group
    };
    group <= 1 || power_of(3) || power_of(5) || power_of(7)
}

impl Layout {
    pub fn compute(size: u64) -> Result<Self> {
        let mut blocks = size / BLOCK_SIZE;
        let inodes_per_block = BLOCK_SIZE / INODE_SIZE;
        // Inodes je Gruppe aus dem Verhältnis, auf volle Blöcke der Inode-Tabelle gerundet.
        let inodes_per_group = (BLOCKS_PER_GROUP * BLOCK_SIZE / BYTES_PER_INODE).next_multiple_of(inodes_per_block);
        let inode_table_blocks = inodes_per_group / inodes_per_block;
        let group_count = |blocks: u64| blocks.div_ceil(BLOCKS_PER_GROUP);
        let descriptor_blocks = |groups: u64| (groups * DESCRIPTOR_SIZE).div_ceil(BLOCK_SIZE);
        let overhead = |group: u32, groups: u64| {
            let copy = if has_superblock(group) { 1 + descriptor_blocks(groups) } else { 0 };
            copy + 2 + inode_table_blocks
        };
        let last = group_count(blocks).saturating_sub(1);
        let last_blocks = blocks - last * BLOCKS_PER_GROUP;
        if last > 0 && last_blocks < overhead(last as u32, last + 1) + MIN_LAST_GROUP_DATA {
            blocks = last * BLOCKS_PER_GROUP;
        }
        let groups = group_count(blocks);
        if groups == 0 || blocks < overhead(0, 1) + 2 * MIN_LAST_GROUP_DATA {
            return Err(Error::FileSystem("the partition is too small for ext3".into()));
        }
        let groups = (0..groups as u32)
            .map(|number| {
                let start = u64::from(number) * BLOCKS_PER_GROUP;
                let has_superblock = has_superblock(number);
                let block_bitmap = start + if has_superblock { 1 + descriptor_blocks(groups) } else { 0 };
                Group {
                    number,
                    start,
                    blocks: (blocks - start).min(BLOCKS_PER_GROUP),
                    has_superblock,
                    block_bitmap,
                    inode_bitmap: block_bitmap + 1,
                    inode_table: block_bitmap + 2,
                    data_start: block_bitmap + 2 + inode_table_blocks,
                }
            })
            .collect();
        Ok(Self {
            blocks,
            inodes_per_group: inodes_per_group as u32,
            inode_table_blocks,
            descriptor_blocks: descriptor_blocks(group_count(blocks)),
            groups,
        })
    }

    pub fn inodes(&self) -> u64 {
        self.groups.len() as u64 * u64::from(self.inodes_per_group)
    }
}

/// Journal size in blocks as mke2fs chooses it, capped at 64 MiB so that it
/// fits contiguously into the first block group.
pub fn journal_blocks(blocks: u64) -> u64 {
    match blocks {
        b if b < 32 * 1024 => 1024,
        b if b < 256 * 1024 => 4096,
        b if b < 512 * 1024 => 8192,
        _ => 16 * 1024,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_superblock_groups() {
        let with: Vec<u32> = (0..60).filter(|g| has_superblock(*g)).collect();
        assert_eq!(with, vec![0, 1, 3, 5, 7, 9, 25, 27, 49]);
    }

    #[test]
    fn groups_cover_the_volume() {
        let layout = Layout::compute(1 << 30).unwrap();
        assert_eq!(layout.groups.len(), 8);
        assert_eq!(layout.inodes_per_group, 8192);
        assert_eq!(layout.inode_table_blocks, 512);
        let second = layout.groups[1];
        assert_eq!(second.block_bitmap, BLOCKS_PER_GROUP + 2);
        assert_eq!(layout.groups[2].block_bitmap, 2 * BLOCKS_PER_GROUP);
        // Eine zu kleine letzte Gruppe fällt weg.
        let trimmed = Layout::compute((1 << 30) + 100 * BLOCK_SIZE).unwrap();
        assert_eq!(trimmed.blocks, layout.blocks);
        assert!(Layout::compute(1 << 20).is_err());
    }
}
