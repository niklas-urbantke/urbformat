// SPDX-License-Identifier: GPL-3.0-or-later
//! Writer for the contents of one file whose size and place are fixed in
//! advance, shared by the FAT32 and exFAT writers.

use std::io::{self, Write};

use crate::{Error, Result};

/// Refuses to write more than announced, so no file overwrites its neighbour.
pub(super) struct LimitedWriter<W: Write> {
    inner: W,
    remaining: u64,
}

impl<W: Write> LimitedWriter<W> {
    pub(super) fn new(inner: W, size: u64) -> Self {
        Self { inner, remaining: size }
    }

    /// Flushes and checks that the file got exactly the announced size.
    pub(super) fn finish(mut self, path: &[String]) -> Result<()> {
        self.inner.flush()?;
        if self.remaining != 0 {
            return Err(Error::FileSystem(format!("{} is shorter than announced", path.join("/"))));
        }
        Ok(())
    }
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() as u64 > self.remaining {
            return Err(io::Error::other("file is longer than announced"));
        }
        let written = self.inner.write(data)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
