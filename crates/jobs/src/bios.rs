// SPDX-License-Identifier: GPL-3.0-or-later
//! BIOS boot in ISO mode. ISOs that boot via ISOLINUX get SYSLINUX on the
//! stick, which reads the same configuration and modules.

use std::io::{Read, Seek};

use urbformat_core::iso9660::{Entry, IsoReader, Tree};
use urbformat_core::syslinux;

use crate::Result;

/// Files in these places are SYSLINUX configurations, it finds them by itself.
const SYSLINUX_CONFIGS: [&str; 3] = ["boot/syslinux/syslinux.cfg", "syslinux/syslinux.cfg", "syslinux.cfg"];
/// Written by the SYSLINUX installation, the copies from the ISO are left out.
pub const REPLACED_FILES: [&str; 2] = ["ldlinux.sys", "ldlinux.c32"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BiosBoot {
    /// Install SYSLINUX, plus /syslinux.cfg with this content if set.
    Syslinux { config: Option<String> },
    /// The stick boots via UEFI only, for this reason.
    Unsupported(String),
}

impl BiosBoot {
    pub fn is_supported(&self) -> bool {
        matches!(self, BiosBoot::Syslinux { .. })
    }
}

fn file_name(entry: &Entry) -> String {
    entry.path.last().map(|name| name.to_ascii_lowercase()).unwrap_or_default()
}

/// Decides how the stick boots via BIOS.
pub fn plan<R: Read + Seek>(iso: &mut IsoReader<R>, tree: &Tree) -> Result<BiosBoot> {
    let Some(isolinux) = tree.entries.iter().find(|e| !e.is_dir && file_name(e) == "isolinux.bin") else {
        return Ok(BiosBoot::Unsupported("the ISO does not boot via ISOLINUX".into()));
    };
    let version = syslinux::isolinux_major_version(&iso.read_file(isolinux)?);
    if version != Some(syslinux::MAJOR_VERSION) {
        let found = version.map_or_else(|| "an unknown version".to_string(), |v| format!("version {v}"));
        return Ok(BiosBoot::Unsupported(format!(
            "the ISO uses ISOLINUX {found}, urbformat brings SYSLINUX {}",
            syslinux::VERSION
        )));
    }
    if SYSLINUX_CONFIGS.iter().any(|path| tree.find(path).is_some()) {
        return Ok(BiosBoot::Syslinux { config: None });
    }
    let dir = &isolinux.path[..isolinux.path.len() - 1];
    let mut config_path = dir.to_vec();
    config_path.push("isolinux.cfg".into());
    if tree.find(&config_path.join("/")).is_none() {
        return Ok(BiosBoot::Unsupported("the ISO has no isolinux.cfg next to isolinux.bin".into()));
    }
    let dir = format!("/{}/", dir.join("/"));
    Ok(BiosBoot::Syslinux { config: Some(syslinux::redirect_config(&dir)) })
}

/// Whether an ISO entry is replaced by the SYSLINUX installation.
pub fn is_replaced(entry: &Entry) -> bool {
    entry.path.len() == 1 && REPLACED_FILES.contains(&file_name(entry).as_str())
}
