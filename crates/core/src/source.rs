// SPDX-License-Identifier: GPL-3.0-or-later
//! Opens an image as a byte stream and transparently decompresses it.
//!
//! The uncompressed size of a compressed image is usually not known in
//! advance. Progress is therefore measured on the file itself: how many bytes
//! of the (possibly compressed) file have been consumed so far. Virtual
//! disks (VHD, VHDX) are the exception: their size is known, but empty
//! blocks are missing in the file, so progress counts the disk's bytes.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::image::{self, Compression, ImageKind};
use crate::virtual_disk::{self, VirtualDiskReader};
use crate::progress::Progress;
use crate::Result;

pub struct ImageSource {
    reader: Box<dyn Read + Send>,
    consumed: Arc<AtomicU64>,
    file_size: u64,
    compression: Option<Compression>,
    uncompressed: Option<u64>,
}

impl ImageSource {
    /// Opens `path`, detects compression and wraps the matching decoder.
    pub fn open(path: &Path) -> Result<Self> {
        let info = image::inspect(path)?;
        let compression = match info.kind {
            ImageKind::Compressed(compression) => Some(compression),
            _ => None,
        };
        let consumed = Arc::new(AtomicU64::new(0));
        let mut file = File::open(path)?;
        if let ImageKind::VirtualDisk { size, .. } = info.kind {
            let map = virtual_disk::probe(&mut file)?.expect("detected as virtual disk above");
            let counting = CountingReader { inner: VirtualDiskReader::new(file, map), consumed: Arc::clone(&consumed) };
            let reader = Box::new(BufReader::with_capacity(1024 * 1024, counting));
            return Ok(Self { reader, consumed, file_size: size, compression: None, uncompressed: Some(size) });
        }
        // ZIP: nur die eine Datei im Archiv, ab ihren Daten gelesen.
        let mut zip_entry = None;
        if compression == Some(Compression::Zip) {
            let entry = crate::zip::single_entry(&mut file)?;
            file.seek(SeekFrom::Start(entry.data_offset))?;
            consumed.store(entry.data_offset, Ordering::Relaxed);
            zip_entry = Some(entry);
        }
        let counting = CountingReader { inner: file, consumed: Arc::clone(&consumed) };
        let buffered = BufReader::with_capacity(1024 * 1024, counting);

        let reader: Box<dyn Read + Send> = match compression {
            None => Box::new(buffered),
            Some(Compression::Gzip) => Box::new(flate2::read::MultiGzDecoder::new(buffered)),
            Some(Compression::Xz) => Box::new(xz2::read::XzDecoder::new_multi_decoder(buffered)),
            Some(Compression::Bzip2) => Box::new(bzip2::read::MultiBzDecoder::new(buffered)),
            Some(Compression::Zstd) => Box::new(zstd::stream::read::Decoder::with_buffer(buffered)?),
            Some(Compression::Zip) => {
                let entry = zip_entry.as_ref().expect("read above");
                let data = buffered.take(entry.compressed_size);
                match entry.method {
                    crate::zip::Method::Stored => Box::new(data),
                    crate::zip::Method::Deflated => Box::new(flate2::read::DeflateDecoder::new(data)),
                }
            }
        };
        let uncompressed = match (&zip_entry, compression) {
            (Some(entry), _) => Some(entry.size),
            (None, None) => Some(info.size),
            (None, Some(_)) => None,
        };

        Ok(Self { reader, consumed, file_size: info.size, compression, uncompressed })
    }

    /// Size of the uncompressed data, if known before reading: plain files
    /// and ZIP archives, which store it.
    pub fn uncompressed_size(&self) -> Option<u64> {
        self.uncompressed
    }

    pub fn compression(&self) -> Option<Compression> {
        self.compression
    }

    /// How much of the file on disk has been read so far.
    pub fn progress(&self) -> Progress {
        Progress { done: self.consumed.load(Ordering::Relaxed), total: Some(self.file_size) }
    }
}

impl Read for ImageSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

/// Counts the bytes read from the underlying file.
struct CountingReader<R> {
    inner: R,
    consumed: Arc<AtomicU64>,
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.consumed.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn sample_data() -> Vec<u8> {
        (0..300_000u32).flat_map(|i| i.to_le_bytes()).collect()
    }

    fn read_all(path: &Path) -> (Vec<u8>, ImageSource) {
        let mut source = ImageSource::open(path).unwrap();
        let mut data = Vec::new();
        source.read_to_end(&mut data).unwrap();
        (data, source)
    }

    #[test]
    fn reads_plain_file_with_known_size() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&sample_data()).unwrap();
        let (data, source) = read_all(file.path());
        assert_eq!(data, sample_data());
        assert_eq!(source.uncompressed_size(), Some(data.len() as u64));
        assert_eq!(source.progress().fraction(), Some(1.0));
    }

    #[test]
    fn decompresses_gzip() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut encoder = flate2::write::GzEncoder::new(file.reopen().unwrap(), flate2::Compression::fast());
        encoder.write_all(&sample_data()).unwrap();
        encoder.finish().unwrap();
        let (data, source) = read_all(file.path());
        assert_eq!(data, sample_data());
        assert_eq!(source.compression(), Some(Compression::Gzip));
        assert_eq!(source.uncompressed_size(), None);
    }

    #[test]
    fn decompresses_xz() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut encoder = xz2::write::XzEncoder::new(file.reopen().unwrap(), 1);
        encoder.write_all(&sample_data()).unwrap();
        encoder.finish().unwrap();
        assert_eq!(read_all(file.path()).0, sample_data());
    }

    #[test]
    fn decompresses_zstd() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let compressed = zstd::encode_all(sample_data().as_slice(), 1).unwrap();
        file.reopen().unwrap().write_all(&compressed).unwrap();
        assert_eq!(read_all(file.path()).0, sample_data());
    }

    #[test]
    fn unpacks_a_zip_archive() {
        let folder = tempfile::tempdir().unwrap();
        let image = folder.path().join("disk.img");
        std::fs::write(&image, sample_data()).unwrap();
        let archive = folder.path().join("disk.zip");
        let Ok(status) = std::process::Command::new("zip").arg("-jq").arg(&archive).arg(&image).status() else {
            eprintln!("zip missing, check skipped");
            return;
        };
        assert!(status.success());
        let (data, source) = read_all(&archive);
        assert_eq!(data, sample_data());
        assert_eq!(source.compression(), Some(Compression::Zip));
        assert_eq!(source.uncompressed_size(), Some(sample_data().len() as u64));
    }

    #[test]
    fn decompresses_bzip2() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut encoder = bzip2::write::BzEncoder::new(file.reopen().unwrap(), bzip2::Compression::fast());
        encoder.write_all(&sample_data()).unwrap();
        encoder.finish().unwrap();
        assert_eq!(read_all(file.path()).0, sample_data());
    }
}
