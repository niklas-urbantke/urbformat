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
                None => println!("DD:    not ISOHybrid, needs ISO mode (not implemented yet)"),
            }
        }
        ImageKind::Disk { partition_table } => println!("Type:  disk image with {partition_table:?} partition table"),
        ImageKind::Compressed(compression) => println!("Type:  {compression:?} compressed image"),
        ImageKind::Unknown => println!("Type:  unknown"),
    }
    Ok(())
}
