// SPDX-License-Identifier: GPL-3.0-or-later
//! Virtual hard disks (VHD and VHDX) as source images and as backup format.
//!
//! Both formats split the disk into blocks that are either stored in the
//! file or missing, in which case they read as zeros. After parsing, a disk
//! is therefore just a block size and a list of file offsets, and one
//! reader serves fixed and dynamic disks of both formats. Differencing
//! disks need their parent and are refused.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use serde::Serialize;

use crate::Result;

pub mod vhd;
pub mod vhdx;
pub(crate) mod vhdx_writer;

pub use vhdx_writer::VhdxWriter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum VirtualDiskFormat {
    Vhd,
    Vhdx,
}

/// Where the blocks of a virtual disk lie in its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockMap {
    pub format: VirtualDiskFormat,
    /// Size of the virtual disk in bytes.
    pub size: u64,
    pub block_size: u64,
    /// File offset of each block, `None` for blocks that read as zeros.
    pub blocks: Vec<Option<u64>>,
}

/// Recognises a VHD or VHDX file; `Ok(None)` for other files.
pub fn probe(file: &mut File) -> Result<Option<BlockMap>> {
    let length = file.metadata()?.len();
    let mut start = [0u8; 8];
    file.seek(SeekFrom::Start(0))?;
    if file.read_exact(&mut start).is_err() {
        return Ok(None);
    }
    let map = if &start == vhdx::SIGNATURE {
        Some(vhdx::parse(file)?)
    } else {
        vhd::parse(file, length)?
    };
    file.seek(SeekFrom::Start(0))?;
    Ok(map)
}

/// Reads the virtual disk as a stream of bytes from its start.
pub struct VirtualDiskReader<R> {
    file: R,
    map: BlockMap,
    position: u64,
    /// Where the file currently stands, to skip needless seeks.
    file_position: Option<u64>,
}

impl<R: Read + Seek> VirtualDiskReader<R> {
    pub fn new(file: R, map: BlockMap) -> Self {
        Self { file, map, position: 0, file_position: None }
    }

    pub fn size(&self) -> u64 {
        self.map.size
    }
}

impl<R: Read + Seek> Read for VirtualDiskReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.map.size || buf.is_empty() {
            return Ok(0);
        }
        let block = self.position / self.map.block_size;
        let within = self.position % self.map.block_size;
        let length = (buf.len() as u64).min(self.map.block_size - within).min(self.map.size - self.position) as usize;
        let read = match self.map.blocks.get(block as usize).copied().flatten() {
            Some(offset) => {
                let at = offset + within;
                if self.file_position != Some(at) {
                    self.file.seek(SeekFrom::Start(at))?;
                }
                let read = self.file.read(&mut buf[..length])?;
                if read == 0 {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the virtual disk file is shorter than its block table says"));
                }
                self.file_position = Some(at + read as u64);
                read
            }
            None => {
                buf[..length].fill(0);
                length
            }
        };
        self.position += read as u64;
        Ok(read)
    }
}

#[cfg(test)]
mod tests;
