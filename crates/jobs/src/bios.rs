// SPDX-License-Identifier: GPL-3.0-or-later
//! BIOS boot in ISO mode. ISOs that boot via ISOLINUX get SYSLINUX on the
//! stick, which reads the same configuration and modules. Otherwise ISOs
//! with GRUB's BIOS modules get GRUB's boot.img and core.img in front of
//! the first partition, as Rufus does (SYSLINUX has precedence there too).
//! Windows media on NTFS boot through the NTFS boot code, which loads
//! BOOTMGR.

use std::io::{Read, Seek};

use urbformat_core::iso9660::{Entry, IsoReader, Tree};
use urbformat_core::{grub2, syslinux, windows};

use crate::file_system::FileSystem;

use crate::Result;

/// Files in these places are SYSLINUX configurations, it finds them by itself.
const SYSLINUX_CONFIGS: [&str; 3] = ["boot/syslinux/syslinux.cfg", "syslinux/syslinux.cfg", "syslinux.cfg"];
/// Written by the SYSLINUX installation, the copies from the ISO are left out.
pub const REPLACED_FILES: [&str; 2] = ["ldlinux.sys", "ldlinux.c32"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BiosBoot {
    /// Install SYSLINUX, plus /syslinux.cfg with this content if set.
    Syslinux { config: Option<String> },
    /// NTFS boot code that loads BOOTMGR from the root directory.
    Bootmgr,
    /// GRUB's boot.img in the MBR and this core.img behind it.
    Grub2 { version: String, core: &'static [u8] },
    /// The stick boots via UEFI only, for this reason.
    Unsupported(String),
}

impl BiosBoot {
    pub fn is_supported(&self) -> bool {
        !matches!(self, BiosBoot::Unsupported(_))
    }

    /// Why the stick does not boot via BIOS, `None` if it does.
    pub fn reason(&self) -> Option<String> {
        match self {
            BiosBoot::Unsupported(reason) => Some(reason.clone()),
            _ => None,
        }
    }

    /// GRUB's core.img lies where GPT keeps its partition table.
    pub fn needs_mbr(&self) -> bool {
        matches!(self, BiosBoot::Grub2 { .. })
    }

    /// Whether the SYSLINUX installation replaces this ISO entry.
    pub fn replaces(&self, entry: &Entry) -> bool {
        matches!(self, BiosBoot::Syslinux { .. }) && is_replaced(entry)
    }
}

fn file_name(entry: &Entry) -> String {
    entry.path.last().map(|name| name.to_ascii_lowercase()).unwrap_or_default()
}

/// Decides how the stick boots via BIOS.
pub fn plan<R: Read + Seek>(iso: &mut IsoReader<R>, tree: &Tree, file_system: FileSystem) -> Result<BiosBoot> {
    if file_system == FileSystem::Ntfs {
        if let Some(medium) = windows::detect(tree) {
            return Ok(if medium.bios {
                BiosBoot::Bootmgr
            } else {
                BiosBoot::Unsupported("the Windows ISO has no BOOTMGR, it only starts via UEFI".into())
            });
        }
    }
    let syslinux = match file_system {
        FileSystem::Fat32 => syslinux_plan(iso, tree)?,
        FileSystem::Exfat => BiosBoot::Unsupported("there is no BIOS boot code for exFAT, the stick only starts via UEFI".into()),
        _ => BiosBoot::Unsupported("SYSLINUX needs FAT32, on NTFS the stick only starts via UEFI".into()),
    };
    if syslinux.is_supported() {
        return Ok(syslinux);
    }
    // Ohne GRUB-Module bleibt die Begründung von SYSLINUX die passende.
    Ok(grub2_plan(iso, tree)?.unwrap_or(syslinux))
}

/// GRUB for BIOS, if the ISO has GRUB's BIOS modules; with an unknown
/// version the reason names it.
fn grub2_plan<R: Read + Seek>(iso: &mut IsoReader<R>, tree: &Tree) -> Result<Option<BiosBoot>> {
    let Some(normal) = tree.find(grub2::NORMAL_MODULE).filter(|e| !e.is_dir) else {
        return Ok(None);
    };
    let module = iso.read_file(normal)?;
    let Some(version) = grub2::version_from_module(&module) else {
        return Ok(Some(BiosBoot::Unsupported("the version of GRUB on the ISO is unknown".into())));
    };
    if let Some(build) = grub2::distribution_build(&module, &version) {
        return Ok(Some(BiosBoot::Unsupported(format!(
            "the ISO uses the distribution build {build} of GRUB, urbformat's GRUB {version} does not fit it"
        ))));
    }
    Ok(Some(match grub2::core_image(&version) {
        Some(core) => BiosBoot::Grub2 { version, core },
        None => BiosBoot::Unsupported(format!(
            "the ISO uses GRUB {version}, urbformat brings GRUB {} for BIOS boot",
            grub2::supported_versions().join(", ")
        )),
    }))
}

fn syslinux_plan<R: Read + Seek>(iso: &mut IsoReader<R>, tree: &Tree) -> Result<BiosBoot> {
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

/// Whether an ISO entry is one of the files SYSLINUX writes itself.
fn is_replaced(entry: &Entry) -> bool {
    entry.path.len() == 1 && REPLACED_FILES.contains(&file_name(entry).as_str())
}
