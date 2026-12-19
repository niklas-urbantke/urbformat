// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes a fresh MBR or GPT partition table.
//!
//! Partitions start at 1 MiB and end on a 1 MiB boundary, as every current
//! partitioning tool does: that suits flash memory and 4K sectors.

use std::io::{Seek, SeekFrom, Write};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Error, Result};

const ALIGNMENT: u64 = 1024 * 1024;
const GPT_ENTRIES: u32 = 128;
const GPT_ENTRY_SIZE: u32 = 128;
const GPT_HEADER_SIZE: u32 = 92;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PartitionScheme {
    Mbr,
    Gpt,
}

/// What a partition will hold, determines its type code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionType {
    Fat32,
    /// NTFS and exFAT share their type codes.
    Ntfs,
    Linux,
    /// EFI system partition, e.g. for the small UEFI:NTFS partition.
    EfiSystem,
}

impl PartitionType {
    fn mbr_code(self) -> u8 {
        match self {
            PartitionType::Fat32 => 0x0c,
            PartitionType::Ntfs => 0x07,
            PartitionType::Linux => 0x83,
            PartitionType::EfiSystem => 0xef,
        }
    }

    fn gpt_guid(self) -> Uuid {
        match self {
            // "Microsoft basic data": wird von Windows, macOS und Linux eingehängt.
            PartitionType::Fat32 | PartitionType::Ntfs => uuid::uuid!("EBD0A0A2-B9E5-4433-87C0-68B6B72699C7"),
            PartitionType::Linux => uuid::uuid!("0FC63DAF-8483-4772-8E79-3D69D8477DE4"),
            PartitionType::EfiSystem => uuid::uuid!("C12A7328-F81F-11D2-BA4B-00A0C93EC93B"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionSpec {
    pub kind: PartitionType,
    /// `None` takes the space the other partitions leave. Only one partition may do that.
    pub size: Option<u64>,
    pub name: String,
}

/// Position of a partition on the drive, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub scheme: PartitionScheme,
    pub disk_size: u64,
    pub sector_size: u64,
    pub partitions: Vec<(PartitionSpec, Placement)>,
    pub mbr_code: MbrCode,
}

/// What the MBR does when a PC boots the drive via BIOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MbrCode {
    /// Print a message and stop, for drives without BIOS boot loader.
    Message(&'static str),
    /// Boot the first partition with this code (440 bytes). With GPT the
    /// partition is marked "legacy BIOS bootable" for it.
    BootLoader(&'static [u8; 440]),
}

impl Layout {
    pub fn plan(scheme: PartitionScheme, disk_size: u64, sector_size: u64, specs: &[PartitionSpec]) -> Result<Self> {
        if !(sector_size == 512 || sector_size == 4096) {
            return Err(Error::Unsupported(format!("sector size {sector_size} is not supported")));
        }
        let end = match scheme {
            // Platz für die Sicherungskopie der GPT am Ende freihalten.
            PartitionScheme::Gpt => disk_size.saturating_sub(gpt_table_sectors(sector_size) * sector_size + sector_size),
            PartitionScheme::Mbr => disk_size,
        } / ALIGNMENT * ALIGNMENT;
        if scheme == PartitionScheme::Mbr && end / sector_size > u64::from(u32::MAX) {
            return Err(Error::Unsupported("MBR cannot address drives larger than 2 TiB, use GPT".into()));
        }

        if specs.iter().filter(|spec| spec.size.is_none()).count() > 1 {
            return Err(Error::Unsupported("only one partition can fill the drive".into()));
        }
        let aligned = |size: u64| size.div_ceil(ALIGNMENT) * ALIGNMENT;
        let fixed: u64 = specs.iter().filter_map(|spec| spec.size).map(aligned).sum();
        let mut offset = ALIGNMENT;
        let mut partitions = Vec::new();
        for spec in specs {
            // Eine Partition ohne feste Größe bekommt, was die anderen übrig lassen,
            // auch wenn danach noch eine kleine Partition folgt (z. B. UEFI:NTFS am Ende).
            let size = match spec.size {
                Some(size) => aligned(size),
                None => end.saturating_sub(ALIGNMENT + fixed),
            };
            if size == 0 || offset + size > end {
                return Err(Error::TargetTooSmall { needed: offset + size.max(ALIGNMENT), available: disk_size });
            }
            partitions.push((spec.clone(), Placement { offset, size }));
            offset += size;
        }
        Ok(Self { scheme, disk_size, sector_size, partitions, mbr_code: MbrCode::Message(crate::bootcode::UEFI_ONLY_DRIVE) })
    }

    /// Clears old partition tables and file system signatures at both ends,
    /// then writes the new table.
    pub fn write<W: Write + Seek>(&self, disk: &mut W) -> Result<()> {
        let first = self.partitions.first().map_or(ALIGNMENT, |(_, p)| p.offset);
        write_zeros(disk, 0, first)?;
        let tail = self.disk_size.saturating_sub(ALIGNMENT).max(first);
        write_zeros(disk, tail, self.disk_size - tail)?;
        // Auch den Anfang jeder Partition leeren, damit keine alte Dateisystemkennung übrig bleibt.
        for (_, placement) in &self.partitions {
            write_zeros(disk, placement.offset, ALIGNMENT.min(placement.size))?;
        }
        match self.scheme {
            PartitionScheme::Mbr => self.write_mbr(disk),
            PartitionScheme::Gpt => self.write_gpt(disk),
        }?;
        disk.flush()?;
        Ok(())
    }

    fn write_mbr<W: Write + Seek>(&self, disk: &mut W) -> Result<()> {
        let mut mbr = boot_code_sector(self.mbr_code);
        mbr[440..444].copy_from_slice(&Uuid::new_v4().as_bytes()[..4]);
        for (index, (spec, placement)) in self.partitions.iter().enumerate().take(4) {
            let start = placement.offset / self.sector_size;
            let count = placement.size / self.sector_size;
            // Die erste Partition ist aktiv, sonst starten manche BIOS-Versionen nicht vom Stick.
            let status = if index == 0 { 0x80 } else { 0x00 };
            mbr[446 + index * 16..462 + index * 16].copy_from_slice(&mbr_entry(status, spec.kind.mbr_code(), start, count));
        }
        mbr[510] = 0x55;
        mbr[511] = 0xaa;
        write_at(disk, 0, &mbr)
    }

    fn write_gpt<W: Write + Seek>(&self, disk: &mut W) -> Result<()> {
        let sector = self.sector_size;
        let last_lba = self.disk_size / sector - 1;
        let table_sectors = gpt_table_sectors(sector);

        let mut entries = vec![0u8; (GPT_ENTRIES * GPT_ENTRY_SIZE) as usize];
        for (index, (spec, placement)) in self.partitions.iter().enumerate() {
            let entry = &mut entries[index * GPT_ENTRY_SIZE as usize..(index + 1) * GPT_ENTRY_SIZE as usize];
            entry[0..16].copy_from_slice(&spec.kind.gpt_guid().to_bytes_le());
            entry[16..32].copy_from_slice(&Uuid::new_v4().to_bytes_le());
            entry[32..40].copy_from_slice(&(placement.offset / sector).to_le_bytes());
            entry[40..48].copy_from_slice(&((placement.offset + placement.size) / sector - 1).to_le_bytes());
            if index == 0 && matches!(self.mbr_code, MbrCode::BootLoader(_)) {
                // Attribut-Bit 2 „legacy BIOS bootable“: danach sucht gptmbr.bin.
                entry[48..56].copy_from_slice(&4u64.to_le_bytes());
            }
            for (i, unit) in spec.name.encode_utf16().take(36).enumerate() {
                entry[56 + i * 2..58 + i * 2].copy_from_slice(&unit.to_le_bytes());
            }
        }
        let entries_crc = crc32fast::hash(&entries);
        let disk_guid = Uuid::new_v4();
        let first_usable = 2 + table_sectors;
        let last_usable = last_lba - table_sectors - 1;

        let header = |current: u64, backup: u64, entries_lba: u64| {
            let mut header = vec![0u8; sector as usize];
            header[0..8].copy_from_slice(b"EFI PART");
            header[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
            header[12..16].copy_from_slice(&GPT_HEADER_SIZE.to_le_bytes());
            header[24..32].copy_from_slice(&current.to_le_bytes());
            header[32..40].copy_from_slice(&backup.to_le_bytes());
            header[40..48].copy_from_slice(&first_usable.to_le_bytes());
            header[48..56].copy_from_slice(&last_usable.to_le_bytes());
            header[56..72].copy_from_slice(&disk_guid.to_bytes_le());
            header[72..80].copy_from_slice(&entries_lba.to_le_bytes());
            header[80..84].copy_from_slice(&GPT_ENTRIES.to_le_bytes());
            header[84..88].copy_from_slice(&GPT_ENTRY_SIZE.to_le_bytes());
            header[88..92].copy_from_slice(&entries_crc.to_le_bytes());
            let crc = crc32fast::hash(&header[..GPT_HEADER_SIZE as usize]);
            header[16..20].copy_from_slice(&crc.to_le_bytes());
            header
        };

        // Schutz-MBR: eine Partition vom Typ 0xEE über das ganze Laufwerk, damit
        // ältere Werkzeuge das Laufwerk nicht für leer halten.
        let mut mbr = boot_code_sector(self.mbr_code);
        mbr[446..462].copy_from_slice(&mbr_entry(0, 0xee, 1, last_lba.min(u64::from(u32::MAX))));
        mbr[510] = 0x55;
        mbr[511] = 0xaa;
        write_at(disk, 0, &mbr)?;

        write_at(disk, sector, &header(1, last_lba, 2))?;
        write_at(disk, 2 * sector, &entries)?;
        let backup_entries = last_lba - table_sectors;
        write_at(disk, backup_entries * sector, &entries)?;
        write_at(disk, last_lba * sector, &header(last_lba, 1, backup_entries))
    }
}

/// First sector with the boot code, partition entries come later.
fn boot_code_sector(code: MbrCode) -> [u8; 512] {
    let mut mbr = [0u8; 512];
    match code {
        MbrCode::Message(message) => {
            let code = crate::bootcode::bios_message(0, message);
            mbr[..code.len()].copy_from_slice(&code);
        }
        MbrCode::BootLoader(code) => mbr[..440].copy_from_slice(code),
    }
    mbr
}

fn gpt_table_sectors(sector_size: u64) -> u64 {
    u64::from(GPT_ENTRIES * GPT_ENTRY_SIZE).div_ceil(sector_size)
}

fn mbr_entry(status: u8, kind: u8, start: u64, count: u64) -> [u8; 16] {
    let mut entry = [0u8; 16];
    entry[0] = status;
    entry[1..4].copy_from_slice(&chs(start));
    entry[4] = kind;
    entry[5..8].copy_from_slice(&chs(start + count.max(1) - 1));
    entry[8..12].copy_from_slice(&(start.min(u64::from(u32::MAX)) as u32).to_le_bytes());
    entry[12..16].copy_from_slice(&(count.min(u64::from(u32::MAX)) as u32).to_le_bytes());
    entry
}

/// CHS address for old BIOS versions, with the usual 255 heads and 63 sectors.
/// Beyond cylinder 1023 the maximum value is written, as by fdisk.
fn chs(lba: u64) -> [u8; 3] {
    const HEADS: u64 = 255;
    const SECTORS: u64 = 63;
    let cylinder = lba / (HEADS * SECTORS);
    if cylinder > 1023 {
        return [0xfe, 0xff, 0xff];
    }
    let head = (lba / SECTORS) % HEADS;
    let sector = lba % SECTORS + 1;
    [head as u8, (sector as u8) | (((cylinder >> 2) & 0xc0) as u8), cylinder as u8]
}

fn write_at<W: Write + Seek>(disk: &mut W, offset: u64, data: &[u8]) -> Result<()> {
    disk.seek(SeekFrom::Start(offset))?;
    disk.write_all(data)?;
    Ok(())
}

fn write_zeros<W: Write + Seek>(disk: &mut W, offset: u64, length: u64) -> Result<()> {
    let zeros = vec![0u8; 64 * 1024];
    disk.seek(SeekFrom::Start(offset))?;
    let mut remaining = length;
    while remaining > 0 {
        let chunk = remaining.min(zeros.len() as u64) as usize;
        disk.write_all(&zeros[..chunk])?;
        remaining -= chunk as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const MIB: u64 = 1024 * 1024;

    fn fat32(size: Option<u64>) -> PartitionSpec {
        PartitionSpec { kind: PartitionType::Fat32, size, name: "Main".into() }
    }

    #[test]
    fn mbr_partition_fills_aligned_drive() {
        let layout = Layout::plan(PartitionScheme::Mbr, 100 * MIB + 12345, 512, &[fat32(None)]).unwrap();
        let mut disk = Cursor::new(vec![0xffu8; (100 * MIB + 12345) as usize]);
        layout.write(&mut disk).unwrap();
        let data = disk.into_inner();
        assert_eq!(&data[510..512], &[0x55, 0xaa]);
        let entry = &data[446..462];
        assert_eq!((entry[0], entry[4]), (0x80, 0x0c));
        assert_eq!(u32::from_le_bytes(entry[8..12].try_into().unwrap()), 2048);
        assert_eq!(u32::from_le_bytes(entry[12..16].try_into().unwrap()) as u64, 99 * MIB / 512);
        // Altes Muster am Ende ist gelöscht.
        assert!(data[data.len() - 512..].iter().all(|&b| b == 0));
    }

    #[test]
    fn gpt_headers_and_entries_are_consistent() {
        let size = 64 * MIB;
        let layout = Layout::plan(PartitionScheme::Gpt, size, 512, &[fat32(None)]).unwrap();
        let mut disk = Cursor::new(vec![0u8; size as usize]);
        layout.write(&mut disk).unwrap();
        let data = disk.into_inner();
        let last = size / 512 - 1;
        for (header_lba, entries_lba) in [(1, 2), (last, last - 32)] {
            let header = &data[(header_lba * 512) as usize..(header_lba * 512 + 92) as usize];
            assert_eq!(&header[0..8], b"EFI PART");
            let mut copy = header.to_vec();
            copy[16..20].fill(0);
            assert_eq!(u32::from_le_bytes(header[16..20].try_into().unwrap()), crc32fast::hash(&copy));
            assert_eq!(u64::from_le_bytes(header[72..80].try_into().unwrap()), entries_lba);
            let entries = &data[(entries_lba * 512) as usize..(entries_lba * 512 + 16384) as usize];
            assert_eq!(u32::from_le_bytes(header[88..92].try_into().unwrap()), crc32fast::hash(entries));
            assert_eq!(u64::from_le_bytes(entries[32..40].try_into().unwrap()), 2048);
            let end = u64::from_le_bytes(entries[40..48].try_into().unwrap());
            assert!(end < u64::from_le_bytes(header[48..56].try_into().unwrap()) + 1);
        }
        assert_eq!(data[446 + 4], 0xee);
    }

    #[test]
    fn several_partitions_follow_each_other() {
        let specs = [fat32(None), PartitionSpec { kind: PartitionType::EfiSystem, size: Some(MIB), name: "UEFI".into() }];
        // Mit GPT endet die letzte Partition vor der Sicherungskopie der Tabelle.
        let layout = Layout::plan(PartitionScheme::Gpt, 64 * MIB, 512, &specs).unwrap();
        assert_eq!(layout.partitions[1].1, Placement { offset: 62 * MIB, size: MIB });
        let specs = [PartitionSpec { kind: PartitionType::EfiSystem, size: Some(MIB), name: "UEFI".into() }, fat32(None)];
        let layout = Layout::plan(PartitionScheme::Mbr, 64 * MIB, 512, &specs).unwrap();
        assert_eq!(layout.partitions[0].1, Placement { offset: MIB, size: MIB });
        assert_eq!(layout.partitions[1].1, Placement { offset: 2 * MIB, size: 62 * MIB });
    }

    #[test]
    fn rejects_drives_that_are_too_small() {
        assert!(matches!(
            Layout::plan(PartitionScheme::Mbr, MIB, 512, &[fat32(None)]),
            Err(Error::TargetTooSmall { .. })
        ));
    }

    #[test]
    fn chs_saturates_after_cylinder_1023() {
        assert_eq!(chs(0), [0, 1, 0]);
        assert_eq!(chs(2048), [32, 33, 0]);
        assert_eq!(chs(u64::from(u32::MAX)), [0xfe, 0xff, 0xff]);
    }

    #[test]
    fn filling_partition_leaves_room_for_a_trailing_one() {
        let specs = [
            PartitionSpec { kind: PartitionType::Ntfs, size: None, name: "WIN".into() },
            PartitionSpec { kind: PartitionType::EfiSystem, size: Some(1 << 20), name: "UEFI_NTFS".into() },
        ];
        let layout = Layout::plan(PartitionScheme::Mbr, 64 << 20, 512, &specs).unwrap();
        let (_, first) = layout.partitions[0];
        let (_, second) = layout.partitions[1];
        assert_eq!(first.offset, ALIGNMENT);
        assert_eq!(second.offset, first.offset + first.size);
        assert_eq!(second.offset + second.size, 64 << 20);
        let two_filling = [specs[0].clone(), specs[0].clone()];
        assert!(Layout::plan(PartitionScheme::Mbr, 64 << 20, 512, &two_filling).is_err());
    }
}
