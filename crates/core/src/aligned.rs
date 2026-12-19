// SPDX-License-Identifier: GPL-3.0-or-later
//! Block-aligned access to a drive.
//!
//! Windows and macOS only accept reads and writes of whole sectors at sector
//! offsets on raw drives. File systems, however, read and write small pieces
//! anywhere. This wrapper keeps one block in memory and turns every access
//! into whole-block reads and writes. On Linux it also cuts down the number
//! of system calls.

use std::io::{self, Read, Seek, SeekFrom, Write};

pub const DEFAULT_BLOCK: usize = 1024 * 1024;

pub struct AlignedDevice<D: Read + Write + Seek> {
    inner: D,
    /// Size of the device, a multiple of the sector size.
    size: u64,
    block_size: usize,
    position: u64,
    block: Option<u64>,
    buffer: Vec<u8>,
    dirty: bool,
}

impl<D: Read + Write + Seek> AlignedDevice<D> {
    /// `block_size` must be a multiple of the sector size, `size` the exact
    /// size of the device.
    pub fn new(inner: D, size: u64, block_size: usize) -> Self {
        Self { inner, size, block_size, position: 0, block: None, buffer: vec![0; block_size], dirty: false }
    }

    pub fn into_inner(mut self) -> io::Result<D> {
        self.flush_block()?;
        Ok(self.inner)
    }

    pub fn get_ref(&self) -> &D {
        &self.inner
    }

    fn block_length(&self, index: u64) -> usize {
        let start = index * self.block_size as u64;
        (self.size - start).min(self.block_size as u64) as usize
    }

    fn flush_block(&mut self) -> io::Result<()> {
        if let (Some(index), true) = (self.block, self.dirty) {
            let length = self.block_length(index);
            self.inner.seek(SeekFrom::Start(index * self.block_size as u64))?;
            self.inner.write_all(&self.buffer[..length])?;
            self.dirty = false;
        }
        Ok(())
    }

    /// Makes `index` the current block. `overwrite` skips reading it when the
    /// caller replaces the whole block anyway.
    fn load_block(&mut self, index: u64, overwrite: bool) -> io::Result<()> {
        if self.block == Some(index) {
            return Ok(());
        }
        self.flush_block()?;
        let length = self.block_length(index);
        if !overwrite {
            self.inner.seek(SeekFrom::Start(index * self.block_size as u64))?;
            self.inner.read_exact(&mut self.buffer[..length])?;
        }
        self.block = Some(index);
        Ok(())
    }
}

impl<D: Read + Write + Seek> Read for AlignedDevice<D> {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.size || data.is_empty() {
            return Ok(0);
        }
        let index = self.position / self.block_size as u64;
        let offset = (self.position % self.block_size as u64) as usize;
        self.load_block(index, false)?;
        let available = self.block_length(index) - offset;
        let length = available.min(data.len());
        data[..length].copy_from_slice(&self.buffer[offset..offset + length]);
        self.position += length as u64;
        Ok(length)
    }
}

impl<D: Read + Write + Seek> Write for AlignedDevice<D> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        if self.position >= self.size {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "write beyond the end of the device"));
        }
        let index = self.position / self.block_size as u64;
        let offset = (self.position % self.block_size as u64) as usize;
        let block_length = self.block_length(index);
        let length = (block_length - offset).min(data.len());
        self.load_block(index, offset == 0 && length == block_length)?;
        self.buffer[offset..offset + length].copy_from_slice(&data[..length]);
        self.dirty = true;
        self.position += length as u64;
        Ok(length)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_block()?;
        self.inner.flush()
    }
}

impl<D: Read + Write + Seek> Seek for AlignedDevice<D> {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let position = match target {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.size.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid seek"))?;
        self.position = position;
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Lässt nur Zugriffe auf ganze Sektoren zu, wie ein rohes Laufwerk unter Windows.
    struct StrictDisk {
        data: Cursor<Vec<u8>>,
    }

    fn check(position: u64, length: usize) -> io::Result<()> {
        if position % 512 != 0 || length % 512 != 0 {
            return Err(io::Error::other(format!("unaligned access at {position}, {length} bytes")));
        }
        Ok(())
    }

    impl Read for StrictDisk {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            check(self.data.position(), data.len())?;
            self.data.read(data)
        }
    }

    impl Write for StrictDisk {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            check(self.data.position(), data.len())?;
            self.data.write(data)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Seek for StrictDisk {
        fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
            self.data.seek(target)
        }
    }

    #[test]
    fn turns_small_accesses_into_aligned_ones() {
        let size = 3 * 4096 + 1024;
        let disk = StrictDisk { data: Cursor::new(vec![0u8; size]) };
        let mut device = AlignedDevice::new(disk, size as u64, 4096);
        device.seek(SeekFrom::Start(4090)).unwrap();
        device.write_all(b"crosses a block boundary").unwrap();
        device.seek(SeekFrom::End(-3)).unwrap();
        device.write_all(b"end").unwrap();
        device.seek(SeekFrom::Start(4090)).unwrap();
        let mut text = [0u8; 7];
        device.read_exact(&mut text).unwrap();
        assert_eq!(&text, b"crosses");
        let data = device.into_inner().unwrap().data.into_inner();
        assert_eq!(&data[4090..4114], b"crosses a block boundary");
        assert_eq!(&data[size - 3..], b"end");
    }

    #[test]
    fn stops_at_the_end_of_the_device() {
        let disk = StrictDisk { data: Cursor::new(vec![0u8; 1024]) };
        let mut device = AlignedDevice::new(disk, 1024, 512);
        device.seek(SeekFrom::Start(1020)).unwrap();
        assert!(device.write_all(b"too long").is_err());
        device.seek(SeekFrom::Start(1020)).unwrap();
        let mut rest = Vec::new();
        device.read_to_end(&mut rest).unwrap();
        assert_eq!(rest.len(), 4);
    }
}
