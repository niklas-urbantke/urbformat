// SPDX-License-Identifier: GPL-3.0-or-later
//! One module per subcommand.

pub mod backup;
pub mod check;
pub mod format;
pub mod hash;
pub mod inspect;
pub mod list;
mod target;
pub mod write;

pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
