// SPDX-License-Identifier: GPL-3.0-or-later
//! One module per subcommand.

pub mod backup;
pub mod hash;
pub mod inspect;
pub mod list;
pub mod write;

pub type Result = std::result::Result<(), Box<dyn std::error::Error>>;
