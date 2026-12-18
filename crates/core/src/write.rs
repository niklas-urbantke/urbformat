// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes an image 1:1 to a target (DD mode) and verifies the result.
//!
//! The target is any `Write + Seek` object: a drive opened by the platform
//! layer or a plain file. Syncing to the hardware is left to the caller,
//! because that is operating system specific.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::progress::{CancelToken, Progress};
use crate::source::ImageSource;
use crate::{Error, Result};

const CHUNK_SIZE: usize = 4 * 1024 * 1024;
/// Area cleared at the end of a drive, where a stale backup GPT may live.
const TAIL_WIPE_SIZE: u64 = 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct WriteOptions {
    /// Size of the target in bytes. `None` for targets that can grow (files).
    pub capacity: Option<u64>,
    /// Drives often only accept writes in whole sectors. The last chunk is
    /// padded with zeros up to this size.
    pub sector_size: Option<u32>,
    /// Clear the last megabyte of the target before writing. A backup GPT
    /// left over from an earlier use would otherwise confuse some firmware.
    pub wipe_tail: bool,
}

/// Writes the whole image to `target` and returns the number of image bytes written.
pub fn write_image<T: Write + Seek>(
    source: &mut ImageSource,
    target: &mut T,
    options: &WriteOptions,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<u64> {
    if let (Some(needed), Some(available)) = (source.uncompressed_size(), options.capacity) {
        if needed > available {
            return Err(Error::TargetTooSmall { needed, available });
        }
    }

    if options.wipe_tail {
        wipe_tail(target, options)?;
    }

    target.seek(SeekFrom::Start(0))?;
    let mut buffer = vec![0u8; CHUNK_SIZE];
    let mut written = 0u64;

    loop {
        cancel.check()?;
        let read = read_full(source, &mut buffer)?;
        if read == 0 {
            break;
        }
        if let Some(available) = options.capacity {
            if written + read as u64 > available {
                // Bei komprimierten Images zeigt sich erst beim Entpacken, dass es nicht passt.
                return Err(Error::TargetTooSmall { needed: written + read as u64, available });
            }
        }
        let length = padded_length(read, options.sector_size);
        buffer[read..length].fill(0);
        target.write_all(&buffer[..length])?;
        written += read as u64;
        on_progress(source.progress());
    }

    target.flush()?;
    Ok(written)
}

/// Compares the first `length` bytes of `target` with the image at `image_path`.
pub fn verify_image<T: Read + Seek>(
    image_path: &Path,
    target: &mut T,
    length: u64,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<()> {
    let mut source = ImageSource::open(image_path)?;
    target.seek(SeekFrom::Start(0))?;
    let mut expected = vec![0u8; CHUNK_SIZE];
    let mut actual = vec![0u8; CHUNK_SIZE];
    let mut offset = 0u64;

    while offset < length {
        cancel.check()?;
        let wanted = CHUNK_SIZE.min((length - offset) as usize);
        let read = read_full(&mut source, &mut expected[..wanted])?;
        let target_read = read_full(target, &mut actual[..read])?;
        if read == 0 || target_read != read {
            return Err(Error::VerifyMismatch { offset: offset + target_read as u64 });
        }
        if let Some(position) = expected[..read].iter().zip(&actual[..read]).position(|(a, b)| a != b) {
            return Err(Error::VerifyMismatch { offset: offset + position as u64 });
        }
        offset += read as u64;
        on_progress(Progress { done: offset, total: Some(length) });
    }
    Ok(())
}

fn wipe_tail<T: Write + Seek>(target: &mut T, options: &WriteOptions) -> Result<()> {
    let Some(capacity) = options.capacity else {
        return Ok(());
    };
    let start = capacity.saturating_sub(TAIL_WIPE_SIZE);
    let sector = u64::from(options.sector_size.unwrap_or(512));
    let start = start - start % sector;
    target.seek(SeekFrom::Start(start))?;
    target.write_all(&vec![0u8; (capacity - start) as usize])?;
    Ok(())
}

fn padded_length(length: usize, sector_size: Option<u32>) -> usize {
    match sector_size {
        Some(sector) if sector > 0 => length.div_ceil(sector as usize) * sector as usize,
        _ => length,
    }
}

/// Reads until `buffer` is full or the end of the stream is reached.
fn read_full<R: Read + ?Sized>(reader: &mut R, buffer: &mut [u8]) -> Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn image_file(data: &[u8]) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(data).unwrap();
        file
    }

    fn write(data: &[u8], target: &mut Cursor<Vec<u8>>, options: &WriteOptions) -> Result<u64> {
        let file = image_file(data);
        let mut source = ImageSource::open(file.path()).unwrap();
        write_image(&mut source, target, options, &CancelToken::new(), &mut |_| {})
    }

    #[test]
    fn writes_image_and_pads_to_sector_size() {
        let data = vec![0xabu8; 1000];
        let mut target = Cursor::new(Vec::new());
        let options = WriteOptions { sector_size: Some(512), ..Default::default() };
        assert_eq!(write(&data, &mut target, &options).unwrap(), 1000);
        let result = target.into_inner();
        assert_eq!(result.len(), 1024);
        assert_eq!(&result[..1000], data.as_slice());
        assert!(result[1000..].iter().all(|b| *b == 0));
    }

    #[test]
    fn rejects_image_larger_than_target() {
        let mut target = Cursor::new(Vec::new());
        let options = WriteOptions { capacity: Some(100), ..Default::default() };
        let result = write(&[1u8; 200], &mut target, &options);
        assert!(matches!(result, Err(Error::TargetTooSmall { needed: 200, available: 100 })));
        assert!(target.into_inner().is_empty(), "nothing must be written");
    }

    #[test]
    fn wipes_stale_data_at_the_end_of_the_target() {
        let capacity = 3 * 1024 * 1024;
        let mut target = Cursor::new(vec![0xffu8; capacity]);
        let options = WriteOptions { capacity: Some(capacity as u64), wipe_tail: true, ..Default::default() };
        write(&[1u8; 4096], &mut target, &options).unwrap();
        let result = target.into_inner();
        assert_eq!(result.len(), capacity);
        assert!(result[capacity - 1024 * 1024..].iter().all(|b| *b == 0));
        assert_eq!(result[4096], 0xff, "data between image and tail stays untouched");
    }

    #[test]
    fn cancelling_stops_before_writing() {
        let file = image_file(&[1u8; 10]);
        let mut source = ImageSource::open(file.path()).unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        let mut target = Cursor::new(Vec::new());
        let result = write_image(&mut source, &mut target, &WriteOptions::default(), &cancel, &mut |_| {});
        assert!(matches!(result, Err(Error::Cancelled)));
        assert!(target.into_inner().is_empty());
    }

    #[test]
    fn verify_detects_matching_and_corrupted_targets() {
        let data: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
        let file = image_file(&data);
        let cancel = CancelToken::new();

        let mut good = Cursor::new(data.clone());
        assert!(verify_image(file.path(), &mut good, data.len() as u64, &cancel, &mut |_| {}).is_ok());

        let mut corrupted = data.clone();
        corrupted[4242] ^= 1;
        let mut bad = Cursor::new(corrupted);
        let result = verify_image(file.path(), &mut bad, data.len() as u64, &cancel, &mut |_| {});
        assert!(matches!(result, Err(Error::VerifyMismatch { offset: 4242 })));
    }
}
