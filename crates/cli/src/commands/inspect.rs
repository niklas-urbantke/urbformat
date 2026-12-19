// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use urbformat_core::image::{self, ImageKind};

use crate::format;

pub fn run(path: &Path) -> super::Result {
    let info = image::inspect(path)?;
    println!("File:  {}", path.display());
    println!("Size:  {}", format::size(info.size));
    match &info.kind {
        ImageKind::Iso(iso) => {
            println!("Type:  ISO 9660");
            println!("Label: {}", iso.volume_label);
            println!("Boot:  {}", if iso.bootable { "El Torito (bootable)" } else { "not bootable" });
            match iso.hybrid {
                Some(table) => println!("DD:    ISOHybrid with {table:?} partition table, suitable for DD mode"),
                None => println!("DD:    not ISOHybrid, needs ISO mode"),
            }
            let boot = urbformat_jobs::iso_boot_support(path)?;
            let firmware = match (boot.bios_unsupported.is_none(), boot.uefi) {
                (true, true) => "BIOS and UEFI",
                (true, false) => "BIOS only",
                (false, true) => "UEFI only",
                (false, false) => "neither BIOS nor UEFI",
            };
            let windows = if boot.windows { ", Windows installation medium" } else { "" };
            println!("ISO mode: {}{windows}, boots via {firmware}", boot.file_system);
            if let Some(reason) = &boot.bios_unsupported {
                println!("          no BIOS boot: {reason}");
            }
            if let Some(persistence) = boot.persistence {
                println!("          persistence possible (partition label {}, see --persistence)", persistence.label());
            }
            for loader in &boot.revoked_loaders {
                println!(
                    "warning: {} is revoked ({}). PCs with current Secure Boot updates only start it with Secure Boot switched off.",
                    loader.path, loader.reason
                );
            }
        }
        ImageKind::Disk { partition_table } => println!("Type:  disk image with {partition_table:?} partition table"),
        ImageKind::Compressed(compression) => println!("Type:  {compression:?} compressed image"),
        ImageKind::VirtualDisk { format, size, partition_table } => {
            let table = partition_table.map_or("no".to_string(), |table| format!("{table:?}"));
            println!("Type:  {format:?} virtual disk of {} with {table} partition table", format::size(*size));
        }
        ImageKind::Unknown => println!("Type:  unknown"),
    }
    Ok(())
}
