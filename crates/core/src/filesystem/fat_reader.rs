// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads FAT file systems through the fatfs crate. Used to verify what the
//! own FAT32 writer produced: an independent implementation catches errors
//! that a check with the same code would miss.

use std::io::{self, Read, Seek, Write};

use fatfs::{FileSystem, FsOptions};

use super::PartitionSlice;
use crate::{Error, Result};

pub struct FatReader<'a, D: Read + Write + Seek> {
    fs: FileSystem<PartitionSlice<'a, D>>,
}

impl<'a, D: Read + Write + Seek> FatReader<'a, D> {
    pub fn open(slice: PartitionSlice<'a, D>) -> Result<Self> {
        let fs = FileSystem::new(slice, FsOptions::new().update_accessed_date(false)).map_err(fs_error)?;
        Ok(Self { fs })
    }

    pub fn volume_label(&self) -> String {
        self.fs.volume_label()
    }

    pub fn is_fat32(&self) -> bool {
        self.fs.fat_type() == fatfs::FatType::Fat32
    }

    /// Lets `compare` read the stored contents of a file.
    pub fn read_file(&mut self, path: &[String], compare: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()> {
        let joined: Vec<String> = path.iter().map(|c| super::fat32_file_name(c)).collect();
        let mut file = self.fs.root_dir().open_file(&joined.join("/")).map_err(fs_error)?;
        compare(&mut file)
    }

    /// Names in a directory, for tests and diagnostics.
    pub fn list(&self, path: &str) -> Result<Vec<String>> {
        let directory = if path.is_empty() { self.fs.root_dir() } else { self.fs.root_dir().open_dir(path).map_err(fs_error)? };
        let mut names = Vec::new();
        for entry in directory.iter() {
            let name = entry.map_err(fs_error)?.file_name();
            if name != "." && name != ".." {
                names.push(name);
            }
        }
        Ok(names)
    }
}

fn fs_error(error: io::Error) -> Error {
    Error::FileSystem(error.to_string())
}

impl<D: Read + Write + Seek> super::TreeReader for FatReader<'_, D> {
    fn read_file(&mut self, path: &[String], compare: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()> {
        FatReader::read_file(self, path, compare)
    }
}
