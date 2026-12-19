// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::{Deref, DerefMut};

/// An opened drive. Besides the file it can hold guards that must live as
/// long as the drive is written: on Windows the locks of its volumes, which
/// keep the system from mounting them again in the middle of writing.
pub struct DriveFile {
    // Reihenfolge wichtig: Felder werden in dieser Reihenfolge freigegeben,
    // die Datei also vor den Sperren.
    file: File,
    _guards: Vec<Box<dyn Send>>,
}

impl DriveFile {
    pub fn new(file: File) -> Self {
        Self { file, _guards: Vec::new() }
    }

    pub fn with_guards(file: File, guards: Vec<Box<dyn Send>>) -> Self {
        Self { file, _guards: guards }
    }
}

impl From<File> for DriveFile {
    fn from(file: File) -> Self {
        Self::new(file)
    }
}

impl Deref for DriveFile {
    type Target = File;

    fn deref(&self) -> &File {
        &self.file
    }
}

impl DerefMut for DriveFile {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.file
    }
}

impl Read for DriveFile {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        self.file.read(data)
    }
}

impl Write for DriveFile {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.file.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for DriveFile {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        self.file.seek(target)
    }
}
