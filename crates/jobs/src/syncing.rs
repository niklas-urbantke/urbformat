// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes through to the drive at regular intervals.
//!
//! Without this, Linux collects gigabytes in memory: the progress bar races to
//! 100 % and then waits a long time in "syncing". Regular syncs keep the
//! progress close to what the stick really managed.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

const SYNC_INTERVAL: u64 = 32 * 1024 * 1024;

/// Writes everything through: on drives with the platform's own rules, on
/// image files with a normal sync.
pub(crate) fn sync(file: &File, is_device: bool) -> crate::Result<()> {
    if is_device {
        urbformat_platform::sync_drive(file)?;
    } else {
        file.sync_all()?;
    }
    Ok(())
}

pub(crate) struct SyncingFile<'a> {
    file: &'a mut File,
    unsynced: u64,
    interval: u64,
}

impl<'a> SyncingFile<'a> {
    /// `enabled` is false for image files, where the cache does no harm.
    pub fn new(file: &'a mut File, enabled: bool) -> Self {
        Self { file, unsynced: 0, interval: if enabled { SYNC_INTERVAL } else { u64::MAX } }
    }
}

impl Read for SyncingFile<'_> {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        self.file.read(data)
    }
}

impl Write for SyncingFile<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let written = self.file.write(data)?;
        self.unsynced += written as u64;
        if self.unsynced >= self.interval {
            // Nur für Laufwerke aktiv, siehe new().
            urbformat_platform::sync_drive(self.file).map_err(|error| io::Error::other(error.to_string()))?;
            self.unsynced = 0;
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for SyncingFile<'_> {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        self.file.seek(target)
    }
}
