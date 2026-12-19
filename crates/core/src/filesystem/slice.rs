// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{self, Read, Seek, SeekFrom, Write};

/// One partition of a drive as its own stream: position 0 is the start of the
/// partition, and nothing can be read or written beyond its end.
pub struct PartitionSlice<'a, D> {
    disk: &'a mut D,
    start: u64,
    size: u64,
    position: u64,
}

impl<'a, D: Seek> PartitionSlice<'a, D> {
    pub fn new(disk: &'a mut D, start: u64, size: u64) -> io::Result<Self> {
        disk.seek(SeekFrom::Start(start))?;
        Ok(Self { disk, start, size, position: 0 })
    }

    fn remaining(&self, wanted: usize) -> usize {
        (self.size.saturating_sub(self.position)).min(wanted as u64) as usize
    }
}

impl<D: Read + Seek> Read for PartitionSlice<'_, D> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = self.remaining(buffer.len());
        let read = self.disk.read(&mut buffer[..length])?;
        self.position += read as u64;
        Ok(read)
    }
}

impl<D: Write + Seek> Write for PartitionSlice<'_, D> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let length = self.remaining(buffer.len());
        if length == 0 && !buffer.is_empty() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "write beyond the end of the partition"));
        }
        let written = self.disk.write(&buffer[..length])?;
        self.position += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.disk.flush()
    }
}

impl<D: Seek> Seek for PartitionSlice<'_, D> {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let position = match target {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.size.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
        }
        .filter(|&p| p <= self.size)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek outside the partition"))?;
        self.disk.seek(SeekFrom::Start(self.start + position))?;
        self.position = position;
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn stays_inside_its_bounds() {
        let mut disk = Cursor::new(vec![0u8; 100]);
        let mut slice = PartitionSlice::new(&mut disk, 10, 20).unwrap();
        slice.write_all(&[1u8; 20]).unwrap();
        assert!(slice.write_all(&[2]).is_err());
        assert_eq!(slice.seek(SeekFrom::End(-5)).unwrap(), 15);
        assert!(slice.seek(SeekFrom::Start(21)).is_err());
        let data = disk.into_inner();
        assert!(data[..10].iter().all(|&b| b == 0));
        assert!(data[10..30].iter().all(|&b| b == 1));
        assert!(data[30..].iter().all(|&b| b == 0));
    }
}
