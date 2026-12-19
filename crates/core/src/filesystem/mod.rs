// SPDX-License-Identifier: GPL-3.0-or-later
//! File systems written directly onto a partition, without the operating
//! system mounting anything. That works the same on every platform and can be
//! tested against plain image files.

mod exfat;
mod exfat_reader;
mod ext;
mod fat32;
mod fat_reader;
mod limited;
mod ntfs;
mod ntfs_reader;
mod slice;

pub use exfat::{ExfatWriter, exfat_label};
pub use exfat_reader::ExfatReader;
pub use ext::{ExtVersion, ext_label, format_ext, is_ext};
pub use fat_reader::FatReader;
pub use ntfs::NtfsWriter;
pub use ntfs_reader::NtfsReader;
pub use fat32::{ATTR_HIDDEN, ATTR_READ_ONLY, ATTR_SYSTEM, Fat32Writer, MAX_FILE_SIZE as FAT32_MAX_FILE_SIZE, fat_label};
pub use slice::PartitionSlice;


use std::io::Write;

use crate::Result;

/// Target of a file copy, independent of the file system.
pub trait TreeWriter {
    /// Creates a directory. Its parent must exist already.
    fn create_dir(&mut self, path: &[String]) -> Result<()>;

    /// Creates a file of exactly `size` bytes and lets `fill` write its contents.
    fn write_file(&mut self, path: &[String], size: u64, fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>) -> Result<()>;
}

/// Source of a verification: reads files back from a written volume.
pub trait TreeReader {
    /// Lets `compare` read the stored contents of a file.
    fn read_file(&mut self, path: &[String], compare: &mut dyn FnMut(&mut dyn std::io::Read) -> Result<()>) -> Result<()>;
}

/// File name as stored on FAT, shared by writer and reader.
fn fat32_file_name(name: &str) -> String {
    name.chars().map(|c| if "\"*/:<>?\\|".contains(c) || c < ' ' { '_' } else { c }).collect()
}
