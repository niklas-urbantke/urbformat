// SPDX-License-Identifier: GPL-3.0-or-later
//! Index entries and B-trees: directory indexes ($I30) and the view indexes
//! of $Secure. Small indexes live in $INDEX_ROOT; larger ones get 4 KiB
//! index blocks in $INDEX_ALLOCATION, built bottom-up from sorted entries.

use super::record::{SECTOR, apply_fixups};

pub const BLOCK_SIZE: usize = 4096;
/// Entries of an index block start here, after header and update sequence array.
const BLOCK_ENTRIES: usize = 0x40;
const BLOCK_USA_OFFSET: usize = 0x28;
const ENTRY_NODE: u16 = 0x01;
const ENTRY_END: u16 = 0x02;
/// Index header flag: the node has child nodes.
const HAS_CHILDREN: u8 = 0x01;

pub const COLLATION_FILE_NAME: u32 = 0x01;
pub const COLLATION_NTOFS_ULONG: u32 = 0x10;
pub const COLLATION_NTOFS_SECURITY_HASH: u32 = 0x12;

/// Entry of a directory index: file reference and $FILE_NAME value as key.
pub fn file_entry(file_reference: u64, key: &[u8]) -> Vec<u8> {
    let length = (0x10 + key.len()).next_multiple_of(8);
    let mut out = vec![0u8; length];
    out[0..8].copy_from_slice(&file_reference.to_le_bytes());
    out[8..10].copy_from_slice(&(length as u16).to_le_bytes());
    out[10..12].copy_from_slice(&(key.len() as u16).to_le_bytes());
    out[0x10..0x10 + key.len()].copy_from_slice(key);
    out
}

/// Entry of a view index: key followed by data, no file reference.
pub fn view_entry(key: &[u8], data: &[u8]) -> Vec<u8> {
    let data_offset = 0x10 + key.len();
    let length = (data_offset + data.len()).next_multiple_of(8);
    let mut out = vec![0u8; length];
    out[0..2].copy_from_slice(&(data_offset as u16).to_le_bytes());
    out[2..4].copy_from_slice(&(data.len() as u16).to_le_bytes());
    out[8..10].copy_from_slice(&(length as u16).to_le_bytes());
    out[10..12].copy_from_slice(&(key.len() as u16).to_le_bytes());
    out[0x10..data_offset].copy_from_slice(key);
    out[data_offset..data_offset + data.len()].copy_from_slice(data);
    out
}

/// Adds the child pointer (VCN of the index block) to an entry.
fn with_child(entry: &[u8], child: Option<u64>) -> Vec<u8> {
    let Some(vcn) = child else { return entry.to_vec() };
    let mut out = entry.to_vec();
    let flags = u16::from_le_bytes([out[12], out[13]]) | ENTRY_NODE;
    out[12..14].copy_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&vcn.to_le_bytes());
    let length = out.len() as u16;
    out[8..10].copy_from_slice(&length.to_le_bytes());
    out
}

fn end_entry(child: Option<u64>) -> Vec<u8> {
    let mut out = vec![0u8; 0x10];
    out[8..10].copy_from_slice(&0x10u16.to_le_bytes());
    out[12..14].copy_from_slice(&ENTRY_END.to_le_bytes());
    with_child(&out, child)
}

/// Entries of one node: (entry, child left of it) plus the child of the end entry.
struct Node {
    entries: Vec<(Vec<u8>, Option<u64>)>,
    last: Option<u64>,
}

impl Node {
    fn encoded(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.entries.iter().flat_map(|(e, child)| with_child(e, *child)).collect();
        out.extend(end_entry(self.last));
        out
    }

    fn size(&self) -> usize {
        self.entries.iter().map(|(e, child)| e.len() + if child.is_some() { 8 } else { 0 }).sum::<usize>()
            + if self.last.is_some() { 0x18 } else { 0x10 }
    }

    fn has_children(&self) -> bool {
        self.last.is_some()
    }
}

/// Index header (offset of entries, used and allocated size, flags) plus entries.
fn header_and_entries(entries: &[u8], allocated: usize, flags: u8) -> Vec<u8> {
    let mut out = vec![0u8; 0x10];
    out[0..4].copy_from_slice(&0x10u32.to_le_bytes());
    out[4..8].copy_from_slice(&((0x10 + entries.len()) as u32).to_le_bytes());
    out[8..12].copy_from_slice(&(allocated.max(0x10 + entries.len()) as u32).to_le_bytes());
    out[12] = flags;
    out.extend_from_slice(entries);
    out
}

pub struct BuiltIndex {
    /// Value of $INDEX_ROOT.
    pub root: Vec<u8>,
    /// Index blocks with fixups applied, VCN = position (one cluster per block).
    pub blocks: Vec<Vec<u8>>,
}

impl BuiltIndex {
    /// Value of the $BITMAP attribute that marks the blocks as used.
    pub fn bitmap(&self) -> Vec<u8> {
        let mut bitmap = vec![0u8; self.blocks.len().div_ceil(64) * 8];
        for index in 0..self.blocks.len() {
            bitmap[index / 8] |= 1 << (index % 8);
        }
        bitmap
    }
}

fn root_value(indexed_type: u32, collation: u32, node: &Node) -> Vec<u8> {
    let mut out = vec![0u8; 0x10];
    out[0..4].copy_from_slice(&indexed_type.to_le_bytes());
    out[4..8].copy_from_slice(&collation.to_le_bytes());
    out[8..12].copy_from_slice(&(BLOCK_SIZE as u32).to_le_bytes());
    out[12] = 1;
    let entries = node.encoded();
    out.extend(header_and_entries(&entries, 0, if node.has_children() { HAS_CHILDREN } else { 0 }));
    out
}

fn block(vcn: u64, node: &Node) -> Vec<u8> {
    let mut out = vec![0u8; BLOCK_SIZE];
    out[0..4].copy_from_slice(b"INDX");
    out[4..6].copy_from_slice(&(BLOCK_USA_OFFSET as u16).to_le_bytes());
    out[6..8].copy_from_slice(&((1 + BLOCK_SIZE / SECTOR) as u16).to_le_bytes());
    out[0x10..0x18].copy_from_slice(&vcn.to_le_bytes());
    let entries = node.encoded();
    let mut header = header_and_entries(&entries, BLOCK_SIZE - 0x18, if node.has_children() { HAS_CHILDREN } else { 0 });
    // Im Block zählt der Versatz ab dem Kopf bei 0x18, die Einträge folgen dem Update-Sequence-Array.
    let offset = (BLOCK_ENTRIES - 0x18) as u32;
    header[0..4].copy_from_slice(&offset.to_le_bytes());
    header[4..8].copy_from_slice(&(offset + entries.len() as u32).to_le_bytes());
    out[0x18..0x28].copy_from_slice(&header[..0x10]);
    out[BLOCK_ENTRIES..BLOCK_ENTRIES + entries.len()].copy_from_slice(&entries);
    apply_fixups(&mut out, BLOCK_USA_OFFSET);
    out
}

/// Builds an index from entries in collation order. `root_small` is the space
/// for entries in $INDEX_ROOT without index blocks, `root_large` the space if
/// $INDEX_ALLOCATION and $BITMAP have to fit into the record as well.
pub fn build(indexed_type: u32, collation: u32, entries: Vec<Vec<u8>>, root_small: usize, root_large: usize) -> BuiltIndex {
    let mut node = Node { entries: entries.into_iter().map(|e| (e, None)).collect(), last: None };
    if node.size() <= root_small {
        return BuiltIndex { root: root_value(indexed_type, collation, &node), blocks: Vec::new() };
    }
    let capacity = BLOCK_SIZE - BLOCK_ENTRIES;
    let mut nodes: Vec<Node> = Vec::new();
    loop {
        if !nodes.is_empty() && node.size() <= root_large {
            break;
        }
        // Eine Ebene in Blöcke aufteilen. Der erste Eintrag, der nicht mehr passt,
        // wandert eine Ebene nach oben und zeigt auf den gerade geschlossenen Block.
        let mut upper = Node { entries: Vec::new(), last: None };
        let mut current = Node { entries: Vec::new(), last: None };
        for (entry, child) in node.entries {
            let grown = current.size() + entry.len() + if child.is_some() { 8 } else { 0 };
            if !current.entries.is_empty() && grown > capacity {
                current.last = child;
                nodes.push(std::mem::replace(&mut current, Node { entries: Vec::new(), last: None }));
                upper.entries.push((entry, Some(nodes.len() as u64 - 1)));
            } else {
                current.entries.push((entry, child));
            }
        }
        current.last = node.last;
        nodes.push(current);
        upper.last = Some(nodes.len() as u64 - 1);
        node = upper;
    }
    let blocks = nodes.iter().enumerate().map(|(vcn, n)| block(vcn as u64, n)).collect();
    BuiltIndex { root: root_value(indexed_type, collation, &node), blocks }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: u32) -> Vec<u8> {
        // 200 Bytes Schlüssel, damit wenige Einträge einen Block füllen.
        let mut key = vec![0u8; 200];
        key[..4].copy_from_slice(&n.to_be_bytes());
        file_entry(u64::from(n), &key)
    }

    /// Liest alle Einträge in Baumreihenfolge zurück (links, Eintrag, ..., rechts).
    fn walk(index: &BuiltIndex) -> Vec<u32> {
        fn node(index: &BuiltIndex, data: &[u8], out: &mut Vec<u32>) {
            let mut offset = 0;
            loop {
                let length = u16::from_le_bytes([data[offset + 8], data[offset + 9]]) as usize;
                let flags = u16::from_le_bytes([data[offset + 12], data[offset + 13]]);
                if flags & ENTRY_NODE != 0 {
                    let vcn = u64::from_le_bytes(data[offset + length - 8..offset + length].try_into().unwrap()) as usize;
                    let mut block = index.blocks[vcn].clone();
                    // Fixups zurücknehmen.
                    for sector in 1..=8 {
                        let end = sector * SECTOR - 2;
                        block[end] = block[BLOCK_USA_OFFSET + 2 * sector];
                        block[end + 1] = block[BLOCK_USA_OFFSET + 2 * sector + 1];
                    }
                    node(index, &block[BLOCK_ENTRIES..], out);
                }
                if flags & ENTRY_END != 0 {
                    return;
                }
                out.push(u32::from_be_bytes(data[offset + 0x10..offset + 0x14].try_into().unwrap()));
                offset += length;
            }
        }
        let mut out = Vec::new();
        node(index, &index.root[0x20..], &mut out);
        out
    }

    #[test]
    fn small_index_stays_resident() {
        let index = build(0x30, COLLATION_FILE_NAME, (0..2).map(entry).collect(), 600, 500);
        assert!(index.blocks.is_empty());
        assert_eq!(walk(&index), vec![0, 1]);
    }

    #[test]
    fn large_index_keeps_order_over_several_levels() {
        for count in [5, 40, 400, 3000] {
            let index = build(0x30, COLLATION_FILE_NAME, (0..count).map(entry).collect(), 600, 300);
            assert!(!index.blocks.is_empty());
            assert_eq!(walk(&index), (0..count).collect::<Vec<_>>(), "{count} entries");
            assert!(index.root.len() - 0x20 <= 300, "root too large for {count}");
        }
    }
}
