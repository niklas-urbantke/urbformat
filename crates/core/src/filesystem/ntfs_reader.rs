// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads NTFS through the ntfs crate. Like the FAT reader it verifies what
//! the own writer produced with an independent implementation.

use std::io::{Read, Seek};

use ntfs::indexes::NtfsFileNameIndex;
use ntfs::{Ntfs, NtfsError, NtfsFile};

use super::PartitionSlice;
use crate::{Error, Result};

pub struct NtfsReader<'a, D: Read + Seek> {
    slice: PartitionSlice<'a, D>,
    ntfs: Ntfs,
}

impl<'a, D: Read + Seek> NtfsReader<'a, D> {
    pub fn open(mut slice: PartitionSlice<'a, D>) -> Result<Self> {
        let mut ntfs = Ntfs::new(&mut slice).map_err(fs_error)?;
        ntfs.read_upcase_table(&mut slice).map_err(fs_error)?;
        Ok(Self { slice, ntfs })
    }

    pub fn volume_label(&mut self) -> Result<String> {
        match self.ntfs.volume_name(&mut self.slice) {
            Some(name) => Ok(name.map_err(fs_error)?.name().to_string_lossy()),
            None => Ok(String::new()),
        }
    }

    fn find(&mut self, path: &[String]) -> Result<NtfsFile<'_>> {
        let mut file = self.ntfs.root_directory(&mut self.slice).map_err(fs_error)?;
        for component in path {
            let name = super::fat32_file_name(component);
            let next = {
                let index = file.directory_index(&mut self.slice).map_err(fs_error)?;
                let mut finder = index.finder();
                let entry = NtfsFileNameIndex::find(&mut finder, &self.ntfs, &mut self.slice, &name)
                    .ok_or_else(|| Error::FileSystem(format!("{} not found", path.join("/"))))?
                    .map_err(fs_error)?;
                entry.to_file(&self.ntfs, &mut self.slice).map_err(fs_error)?
            };
            file = next;
        }
        Ok(file)
    }

    /// Lets `compare` read the stored contents of a file.
    pub fn read_file(&mut self, path: &[String], compare: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()> {
        let file = self.find(path)?;
        // `find` leiht sich den Leser; für die Daten wird er erneut gebraucht.
        let record = file.file_record_number();
        let file = self.ntfs.file(&mut self.slice, record).map_err(fs_error)?;
        let item = file
            .data(&mut self.slice, "")
            .ok_or_else(|| Error::FileSystem(format!("{} has no data", path.join("/"))))?
            .map_err(fs_error)?;
        let attribute = item.to_attribute().map_err(fs_error)?;
        let value = attribute.value(&mut self.slice).map_err(fs_error)?;
        let mut reader = value.attach(&mut self.slice);
        compare(&mut reader)
    }

    /// Names in a directory, for tests and diagnostics.
    pub fn list(&mut self, path: &[String]) -> Result<Vec<String>> {
        let record = self.find(path)?.file_record_number();
        let directory = self.ntfs.file(&mut self.slice, record).map_err(fs_error)?;
        let index = directory.directory_index(&mut self.slice).map_err(fs_error)?;
        let mut entries = index.entries();
        let mut names = Vec::new();
        while let Some(entry) = entries.next(&mut self.slice) {
            let entry = entry.map_err(fs_error)?;
            if let Some(key) = entry.key() {
                names.push(key.map_err(fs_error)?.name().to_string_lossy());
            }
        }
        Ok(names)
    }
}

fn fs_error(error: NtfsError) -> Error {
    Error::FileSystem(error.to_string())
}

impl<D: Read + Seek> super::TreeReader for NtfsReader<'_, D> {
    fn read_file(&mut self, path: &[String], compare: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()> {
        NtfsReader::read_file(self, path, compare)
    }
}
