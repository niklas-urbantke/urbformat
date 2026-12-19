// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes a dynamic VHDX from a stream of disk contents. Blocks that are all
//! zeros are not stored, so a backup of a half empty stick stays small.
//!
//! Layout of the file, every part aligned to 1 MiB as the specification
//! demands for the log, the regions and the payload:
//! 0: file identifier, 64 KiB and 128 KiB: headers, 192 KiB and 256 KiB:
//! region tables, 1 MiB: empty log, 2 MiB: metadata, 3 MiB: BAT, then the
//! payload blocks in the order they were written.

use std::io::{self, Seek, SeekFrom, Write};

use super::vhdx::*;
use crate::{Error, Result};

/// Block size Hyper-V uses for dynamic disks.
pub const BLOCK_SIZE: u64 = 32 * MIB;
const LOGICAL_SECTOR: u64 = 512;
const PHYSICAL_SECTOR: u32 = 4096;
/// Largest disk the format describes (64 TiB).
pub const MAX_SIZE: u64 = 64 * 1024 * 1024 * MIB;
const LOG_OFFSET: u64 = MIB;
const LOG_LENGTH: u32 = MIB as u32;
const METADATA_OFFSET: u64 = 2 * MIB;
const METADATA_LENGTH: u32 = MIB as u32;
const BAT_OFFSET: u64 = 3 * MIB;
/// Metadata flags: IsVirtualDisk and IsRequired.
const VIRTUAL_DISK_REQUIRED: u32 = 2 | 4;
const REQUIRED: u32 = 4;

pub struct VhdxWriter<W: Write + Seek> {
    out: W,
    size: u64,
    /// Bytes of the disk received so far.
    received: u64,
    buffer: Vec<u8>,
    bat: Vec<u64>,
    next_block: u64,
    /// Where the next stored block goes.
    data_end: u64,
    chunk_ratio: u64,
    ids: [[u8; 16]; 3],
}

impl<W: Write + Seek> VhdxWriter<W> {
    /// `ids`: virtual disk ID, file write GUID and data write GUID, random
    /// for every new file.
    pub fn new(out: W, size: u64, ids: [[u8; 16]; 3]) -> Result<Self> {
        Self::check_size(size)?;
        let chunk_ratio = chunk_ratio(LOGICAL_SECTOR, BLOCK_SIZE);
        let entries = bat_entries(size, BLOCK_SIZE, chunk_ratio);
        Ok(Self {
            out,
            size,
            received: 0,
            buffer: Vec::with_capacity(BLOCK_SIZE as usize),
            bat: vec![0; entries as usize],
            next_block: 0,
            data_end: BAT_OFFSET + Self::bat_length(entries),
            chunk_ratio,
            ids,
        })
    }

    /// Whether a disk of `size` bytes fits into a VHDX.
    pub fn check_size(size: u64) -> Result<()> {
        if size == 0 || size % LOGICAL_SECTOR != 0 || size > MAX_SIZE {
            return Err(Error::Unsupported("VHDX holds up to 64 TB in whole sectors".into()));
        }
        Ok(())
    }

    fn bat_length(entries: u64) -> u64 {
        (entries * 8).div_ceil(MIB).max(1) * MIB
    }

    fn store_block(&mut self) -> io::Result<()> {
        let index = bat_index(self.next_block, self.chunk_ratio) as usize;
        if self.buffer.iter().all(|&b| b == 0) {
            self.bat[index] = PAYLOAD_BLOCK_ZERO;
        } else {
            // Der letzte Block wird auf volle Länge aufgefüllt, Blöcke liegen immer ganz in der Datei.
            self.buffer.resize(BLOCK_SIZE as usize, 0);
            self.out.seek(SeekFrom::Start(self.data_end))?;
            self.out.write_all(&self.buffer)?;
            self.bat[index] = ((self.data_end / MIB) << 20) | PAYLOAD_BLOCK_FULLY_PRESENT;
            self.data_end += BLOCK_SIZE;
        }
        self.buffer.clear();
        self.next_block += 1;
        Ok(())
    }

    /// Writes the tables once all of the disk was received.
    pub fn finish(mut self) -> Result<W> {
        if self.received != self.size {
            return Err(Error::Unsupported(format!("the VHDX got {} of {} bytes", self.received, self.size)));
        }
        if !self.buffer.is_empty() {
            self.store_block()?;
        }
        let mut identifier = vec![0u8; KIB64 as usize];
        identifier[..8].copy_from_slice(SIGNATURE);
        for (index, unit) in "urbformat".encode_utf16().enumerate() {
            identifier[8 + 2 * index..10 + 2 * index].copy_from_slice(&unit.to_le_bytes());
        }
        self.write_at(0, &identifier)?;
        for (sequence, offset) in HEADER_OFFSETS.into_iter().enumerate() {
            let header = self.header(sequence as u64 + 1);
            self.write_at(offset, &header)?;
        }
        let regions = self.region_table();
        for offset in REGION_TABLE_OFFSETS {
            self.write_at(offset, &regions)?;
        }
        self.write_at(LOG_OFFSET, &vec![0u8; LOG_LENGTH as usize])?;
        let metadata = self.metadata();
        self.write_at(METADATA_OFFSET, &metadata)?;
        let bat: Vec<u8> = self.bat.iter().flat_map(|entry| entry.to_le_bytes()).collect();
        self.write_at(BAT_OFFSET, &bat)?;
        // Ohne gespeicherten Block muss die Datei trotzdem bis zum Ende der BAT-Region reichen.
        if self.data_end == BAT_OFFSET + Self::bat_length(self.bat.len() as u64) {
            let end = self.data_end;
            self.write_at(end - 1, &[0])?;
        }
        self.out.flush()?;
        Ok(self.out)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.out.seek(SeekFrom::Start(offset))?;
        self.out.write_all(data)
    }

    fn header(&self, sequence: u64) -> Vec<u8> {
        let mut header = vec![0u8; HEADER_SIZE];
        header[..4].copy_from_slice(b"head");
        header[8..16].copy_from_slice(&sequence.to_le_bytes());
        header[16..32].copy_from_slice(&self.ids[1]);
        header[32..48].copy_from_slice(&self.ids[2]);
        // Log-GUID bleibt null: das Protokoll ist leer.
        header[66..68].copy_from_slice(&1u16.to_le_bytes());
        header[68..72].copy_from_slice(&LOG_LENGTH.to_le_bytes());
        header[72..80].copy_from_slice(&LOG_OFFSET.to_le_bytes());
        seal(&mut header);
        header
    }

    fn region_table(&self) -> Vec<u8> {
        let mut table = vec![0u8; REGION_TABLE_SIZE];
        table[..4].copy_from_slice(b"regi");
        table[8..12].copy_from_slice(&2u32.to_le_bytes());
        let bat_length = Self::bat_length(self.bat.len() as u64) as u32;
        for (index, (guid, offset, length)) in
            [(BAT_REGION, BAT_OFFSET, bat_length), (METADATA_REGION, METADATA_OFFSET, METADATA_LENGTH)].into_iter().enumerate()
        {
            let entry = &mut table[16 + 32 * index..48 + 32 * index];
            entry[..16].copy_from_slice(&guid);
            entry[16..24].copy_from_slice(&offset.to_le_bytes());
            entry[24..28].copy_from_slice(&length.to_le_bytes());
            entry[28..32].copy_from_slice(&1u32.to_le_bytes());
        }
        seal(&mut table);
        table
    }

    fn metadata(&self) -> Vec<u8> {
        let mut file_parameters = (BLOCK_SIZE as u32).to_le_bytes().to_vec();
        file_parameters.extend_from_slice(&0u32.to_le_bytes());
        let items: [([u8; 16], Vec<u8>, u32); 5] = [
            (FILE_PARAMETERS, file_parameters, REQUIRED),
            (VIRTUAL_DISK_SIZE, self.size.to_le_bytes().to_vec(), VIRTUAL_DISK_REQUIRED),
            (VIRTUAL_DISK_ID, self.ids[0].to_vec(), VIRTUAL_DISK_REQUIRED),
            (LOGICAL_SECTOR_SIZE, (LOGICAL_SECTOR as u32).to_le_bytes().to_vec(), VIRTUAL_DISK_REQUIRED),
            (PHYSICAL_SECTOR_SIZE, PHYSICAL_SECTOR.to_le_bytes().to_vec(), VIRTUAL_DISK_REQUIRED),
        ];
        let mut region = vec![0u8; METADATA_LENGTH as usize];
        region[..8].copy_from_slice(b"metadata");
        region[10..12].copy_from_slice(&(items.len() as u16).to_le_bytes());
        // Die Werte liegen hinter der 64 KiB großen Tabelle.
        let mut value_offset = METADATA_TABLE_SIZE;
        for (index, (guid, value, flags)) in items.iter().enumerate() {
            let entry = &mut region[32 + 32 * index..64 + 32 * index];
            entry[..16].copy_from_slice(guid);
            entry[16..20].copy_from_slice(&(value_offset as u32).to_le_bytes());
            entry[20..24].copy_from_slice(&(value.len() as u32).to_le_bytes());
            entry[24..28].copy_from_slice(&flags.to_le_bytes());
            region[value_offset..value_offset + value.len()].copy_from_slice(value);
            value_offset += value.len().next_multiple_of(8);
        }
        region
    }
}

impl<W: Write + Seek> Write for VhdxWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let room = (BLOCK_SIZE as usize - self.buffer.len()).min((self.size - self.received) as usize);
        if room == 0 && !data.is_empty() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "more data than the size of the VHDX"));
        }
        let taken = data.len().min(room);
        self.buffer.extend_from_slice(&data[..taken]);
        self.received += taken as u64;
        if self.buffer.len() == BLOCK_SIZE as usize {
            self.store_block()?;
        }
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
