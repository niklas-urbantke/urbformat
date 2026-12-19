// SPDX-License-Identifier: GPL-3.0-or-later
//! Platform-independent core of urbformat.
//!
//! Nothing in this crate talks to the operating system directly. Drives are
//! handled as plain `Read`/`Write`/`Seek` objects, so every function can be
//! tested against ordinary files.

pub mod aligned;
pub mod bootcode;
pub mod crc32c;
pub mod error;
pub mod filesystem;
pub mod freedos;
pub mod grub2;
pub mod grub4dos;
pub mod hash;
pub mod image;
pub mod iso9660;
pub mod partition;
pub mod progress;
pub mod secureboot;
pub mod source;
pub mod surface;
pub mod syslinux;
pub mod uefi_shell;
pub mod virtual_disk;
pub mod windows;
pub mod write;
pub mod zip;

pub use error::{Error, Result};
