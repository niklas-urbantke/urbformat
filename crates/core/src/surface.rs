// SPDX-License-Identifier: GPL-3.0-or-later
//! Surface test of a drive: write a test pattern, read it back, compare.
//!
//! The pattern depends on the position of every 8-byte word. That way the
//! test not only finds sectors that return wrong data, but also fake sticks
//! that report more capacity than they have: they map high addresses back to
//! low ones, and the data read there then carries the wrong position.

use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};

use crate::Result;
use crate::progress::{CancelToken, Progress};

pub const SECTOR: u64 = 512;
const BLOCK: usize = 1024 * 1024;

/// Errors beyond this fraction of the tested range, all at the end, mean
/// the drive is smaller than it claims.
const FAKE_MIN_SHARE: f64 = 0.02;

/// Pattern seed of a pass. Every pass uses different data, so stuck bits show
/// up even where an earlier pass happened to write a matching value.
pub fn pass_seed(pass: u32) -> u64 {
    0x7572_6266_6f72_6d61 ^ u64::from(pass).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

fn splitmix(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// Fills `buffer` with the pattern for the drive range starting at `offset`
/// (a multiple of 8).
pub fn fill_pattern(buffer: &mut [u8], offset: u64, seed: u64) {
    for (index, word) in buffer.chunks_exact_mut(8).enumerate() {
        let position = offset / 8 + index as u64;
        word.copy_from_slice(&splitmix(position ^ seed).to_le_bytes());
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SurfaceReport {
    /// Tested bytes, a multiple of the sector size.
    pub tested: u64,
    pub passes: u32,
    /// Sectors that failed in at least one pass.
    pub bad_sectors: u64,
    /// Offset of the first bad sector.
    pub first_bad: Option<u64>,
    /// Set when every sector from some point to the end failed: the drive is
    /// most likely a fake and only this many bytes are usable.
    pub usable_size: Option<u64>,
}

/// Tracks bad sectors as sorted, merged ranges, so that a fake 64 GB stick
/// with 60 GB of errors does not need a huge list.
#[derive(Debug, Default)]
pub struct BadRanges(Vec<(u64, u64)>);

impl BadRanges {
    pub fn add(&mut self, start: u64, end: u64) {
        if let Some(last) = self.0.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            return;
        }
        self.0.push((start, end));
    }

    /// Merges the ranges of another pass.
    pub fn merge(&mut self, other: &BadRanges) {
        let mut all: Vec<(u64, u64)> = self.0.iter().chain(other.0.iter()).copied().collect();
        all.sort_unstable();
        self.0.clear();
        for (start, end) in all {
            self.add(start, end);
        }
    }

    pub fn report(&self, tested: u64, passes: u32) -> SurfaceReport {
        let bad_bytes: u64 = self.0.iter().map(|(start, end)| end - start).sum();
        let first_bad = self.0.first().map(|range| range.0);
        let usable_size = self.0.last().and_then(|&(start, end)| {
            let tail = end - start;
            (end == tested && tail as f64 >= tested as f64 * FAKE_MIN_SHARE).then_some(start)
        });
        SurfaceReport { tested, passes, bad_sectors: bad_bytes / SECTOR, first_bad, usable_size }
    }
}

/// Writes the pattern over `length` bytes. Blocks that fail to write are
/// recorded as bad and skipped.
pub fn write_pass<D: Write + Seek>(
    device: &mut D,
    length: u64,
    seed: u64,
    bad: &mut BadRanges,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<()> {
    let mut buffer = vec![0u8; BLOCK];
    let mut offset = 0;
    device.seek(SeekFrom::Start(0))?;
    while offset < length {
        cancel.check()?;
        let size = (length - offset).min(BLOCK as u64) as usize;
        fill_pattern(&mut buffer[..size], offset, seed);
        if let Err(error) = device.write_all(&buffer[..size]) {
            if error.kind() == ErrorKind::Interrupted {
                continue;
            }
            bad.add(offset, offset + size as u64);
            device.seek(SeekFrom::Start(offset + size as u64))?;
        }
        offset += size as u64;
        on_progress(Progress { done: offset, total: Some(length) });
    }
    device.flush()?;
    Ok(())
}

/// Offsets for the capacity probe: spread over the whole drive, denser at
/// the start, never the first megabyte.
fn probe_offsets(capacity: u64) -> Vec<u64> {
    let mut offsets = Vec::new();
    let mut step = BLOCK as u64;
    while step < capacity {
        offsets.push(step);
        offsets.push(step + step / 2);
        step *= 2;
    }
    offsets.push(capacity.saturating_sub(SECTOR) / SECTOR * SECTOR);
    offsets.retain(|&offset| offset >= BLOCK as u64 && offset + SECTOR <= capacity);
    offsets.sort_unstable();
    offsets.dedup();
    offsets
}

/// Quick check for fake capacity: writes one marked sector at spread
/// offsets, then reads all of them back. Fake drives map addresses beyond
/// their real size back to lower ones, so reading there returns a marker
/// from elsewhere. The markers are written from high to low offsets: then
/// every marker below the real size is written last at its place and stays
/// intact. Returns `None` if all markers are fine, otherwise the offset of
/// the last good marker before the first bad one, an estimate of the real
/// size.
///
/// `before_reading` has to make sure the reads reach the drive, not a cache.
pub fn probe_capacity<D: Read + Write + Seek>(
    device: &mut D,
    capacity: u64,
    seed: u64,
    before_reading: &mut dyn FnMut(&mut D) -> Result<()>,
) -> Result<Option<u64>> {
    let offsets = probe_offsets(capacity);
    let mut sector = [0u8; SECTOR as usize];
    for &offset in offsets.iter().rev() {
        fill_pattern(&mut sector, offset, seed);
        device.seek(SeekFrom::Start(offset))?;
        // Ein Schreibfehler zählt hier wie ein falscher Marker beim Lesen.
        let _ = device.write_all(&sector);
    }
    device.flush()?;
    before_reading(device)?;
    let mut expected = [0u8; SECTOR as usize];
    let mut last_good = 0;
    for &offset in &offsets {
        fill_pattern(&mut expected, offset, seed);
        device.seek(SeekFrom::Start(offset))?;
        if device.read_exact(&mut sector).is_err() || sector != expected {
            return Ok(Some(last_good));
        }
        last_good = offset;
    }
    Ok(None)
}

/// Reads the range back and records every sector that differs from the pattern.
pub fn read_pass<D: Read + Seek>(
    device: &mut D,
    length: u64,
    seed: u64,
    bad: &mut BadRanges,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<()> {
    let mut expected = vec![0u8; BLOCK];
    let mut actual = vec![0u8; BLOCK];
    let mut offset = 0;
    device.seek(SeekFrom::Start(0))?;
    while offset < length {
        cancel.check()?;
        let size = (length - offset).min(BLOCK as u64) as usize;
        fill_pattern(&mut expected[..size], offset, seed);
        match device.read_exact(&mut actual[..size]) {
            Ok(()) => {
                for (index, (want, got)) in
                    expected[..size].chunks(SECTOR as usize).zip(actual[..size].chunks(SECTOR as usize)).enumerate()
                {
                    if want != got {
                        let start = offset + index as u64 * SECTOR;
                        bad.add(start, start + SECTOR);
                    }
                }
            }
            Err(_) => {
                bad.add(offset, offset + size as u64);
                device.seek(SeekFrom::Start(offset + size as u64))?;
            }
        }
        offset += size as u64;
        on_progress(Progress { done: offset, total: Some(length) });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn scan<D: Read + Write + Seek>(device: &mut D, length: u64, passes: u32) -> SurfaceReport {
        let mut all = BadRanges::default();
        for pass in 0..passes {
            let mut bad = BadRanges::default();
            write_pass(device, length, pass_seed(pass), &mut bad, &CancelToken::new(), &mut |_| {}).unwrap();
            read_pass(device, length, pass_seed(pass), &mut bad, &CancelToken::new(), &mut |_| {}).unwrap();
            all.merge(&bad);
        }
        all.report(length, passes)
    }

    /// Fake stick: only `real` bytes exist, higher addresses wrap around.
    struct FakeStick {
        data: Vec<u8>,
        position: u64,
    }

    impl Read for FakeStick {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            for byte in buf.iter_mut() {
                *byte = self.data[(self.position % self.data.len() as u64) as usize];
                self.position += 1;
            }
            Ok(buf.len())
        }
    }

    impl Write for FakeStick {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let len = self.data.len() as u64;
            for byte in buf {
                self.data[(self.position % len) as usize] = *byte;
                self.position += 1;
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Seek for FakeStick {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            if let SeekFrom::Start(offset) = pos {
                self.position = offset;
            }
            Ok(self.position)
        }
    }

    #[test]
    fn healthy_drive_has_no_errors() {
        let mut device = Cursor::new(vec![0u8; 3 * BLOCK + 4096]);
        let report = scan(&mut device, 3 * BLOCK as u64 + 4096, 2);
        assert_eq!(report.bad_sectors, 0);
        assert_eq!(report.first_bad, None);
        assert_eq!(report.usable_size, None);
    }

    #[test]
    fn probe_detects_wrapping_fake_stick() {
        let real = 8 * BLOCK;
        let mut device = FakeStick { data: vec![0; real], position: 0 };
        let claimed = 64 * BLOCK as u64;
        let estimate = probe_capacity(&mut device, claimed, 7, &mut |_| Ok(())).unwrap();
        assert_eq!(estimate, Some(real as u64));
        // Der volle Durchlauf findet den Schaden ebenfalls.
        assert!(scan(&mut device, claimed, 1).bad_sectors > 0);

        // Die Schätzung liegt nie über der echten Größe und höchstens um die
        // Hälfte darunter, auch wenn die echte Größe keine Zweierpotenz ist.
        for real_blocks in [3, 6, 20, 40] {
            let real = real_blocks * BLOCK;
            let mut device = FakeStick { data: vec![0; real], position: 0 };
            let estimate = probe_capacity(&mut device, claimed, 9, &mut |_| Ok(())).unwrap().unwrap();
            assert!(estimate <= real as u64 && estimate >= real as u64 / 2, "{real}: {estimate}");
        }
    }

    #[test]
    fn probe_passes_on_real_capacity() {
        let size = 64 * BLOCK;
        let mut device = Cursor::new(vec![0u8; size]);
        assert_eq!(probe_capacity(&mut device, size as u64, 7, &mut |_| Ok(())).unwrap(), None);
        let offsets = probe_offsets(size as u64);
        assert_eq!(offsets.first(), Some(&(BLOCK as u64)));
        assert_eq!(offsets.last(), Some(&(size as u64 - SECTOR)));
    }

    #[test]
    fn failing_tail_means_smaller_drive() {
        // Sticks, die Schreibzugriffe hinter der echten Größe verwerfen.
        let mut bad = BadRanges::default();
        bad.add(6 * BLOCK as u64, 8 * BLOCK as u64);
        let report = bad.report(8 * BLOCK as u64, 1);
        assert_eq!(report.usable_size, Some(6 * BLOCK as u64));
        assert_eq!(report.bad_sectors, 2 * BLOCK as u64 / SECTOR);
    }

    #[test]
    fn counts_corrupted_sectors() {
        let length = 2 * BLOCK as u64;
        let mut device = Cursor::new(vec![0u8; length as usize]);
        let mut bad = BadRanges::default();
        write_pass(&mut device, length, 1, &mut bad, &CancelToken::new(), &mut |_| {}).unwrap();
        // Zwei Sektoren nachträglich beschädigen, wie bei verlorenen Bits.
        device.get_mut()[5000] ^= 0x10;
        device.get_mut()[BLOCK + 3] ^= 0x01;
        read_pass(&mut device, length, 1, &mut bad, &CancelToken::new(), &mut |_| {}).unwrap();
        let report = bad.report(length, 1);
        assert_eq!(report.bad_sectors, 2);
        assert_eq!(report.first_bad, Some(4608));
        assert_eq!(report.usable_size, None);
    }

    #[test]
    fn pattern_depends_on_position_and_seed() {
        let mut a = [0u8; 16];
        let mut b = [0u8; 16];
        fill_pattern(&mut a, 0, 1);
        fill_pattern(&mut b, 8, 1);
        assert_eq!(a[8..], b[..8]);
        fill_pattern(&mut b, 0, 2);
        assert_ne!(a, b);
    }

    #[test]
    fn merges_ranges() {
        let mut first = BadRanges::default();
        first.add(0, 512);
        first.add(512, 1024);
        first.add(4096, 4608);
        let mut second = BadRanges::default();
        second.add(1024, 1536);
        first.merge(&second);
        assert_eq!(first.0, vec![(0, 1536), (4096, 4608)]);
    }
}
