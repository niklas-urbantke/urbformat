// SPDX-License-Identifier: GPL-3.0-or-later
//! Short name directory entries and DOS time stamps.

use std::time::{SystemTime, UNIX_EPOCH};

pub const ATTR_READ_ONLY: u8 = 0x01;
pub const ATTR_HIDDEN: u8 = 0x02;
pub const ATTR_SYSTEM: u8 = 0x04;
pub const ATTR_DIRECTORY: u8 = 0x10;
pub const ATTR_ARCHIVE: u8 = 0x20;
pub const ATTR_VOLUME_ID: u8 = 0x08;

/// Date and time in DOS format, as stored in directory entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DosTime {
    pub date: u16,
    pub time: u16,
}

impl DosTime {
    pub fn now() -> Self {
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        Self::from_unix(seconds)
    }

    /// FAT kennt keine Zeitzonen. Wie mkfs.fat wird UTC geschrieben.
    pub fn from_unix(seconds: u64) -> Self {
        let days = (seconds / 86_400) as i64;
        let remainder = seconds % 86_400;
        let (year, month, day) = civil_from_days(days);
        let year = year.clamp(1980, 2107);
        Self {
            date: (((year - 1980) as u16) << 9) | ((month as u16) << 5) | day as u16,
            time: (((remainder / 3600) as u16) << 11) | ((((remainder / 60) % 60) as u16) << 5) | ((remainder % 60) / 2) as u16,
        }
    }
}

/// Gregorian date from days since 1970-01-01 (algorithm by Howard Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub fn short_entry(name: &[u8; 11], attributes: u8, case_flags: u8, cluster: u32, size: u32, time: DosTime) -> [u8; 32] {
    let mut entry = [0u8; 32];
    entry[0..11].copy_from_slice(name);
    entry[11] = attributes;
    entry[12] = case_flags;
    entry[14..16].copy_from_slice(&time.time.to_le_bytes());
    entry[16..18].copy_from_slice(&time.date.to_le_bytes());
    entry[18..20].copy_from_slice(&time.date.to_le_bytes());
    entry[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    entry[22..24].copy_from_slice(&time.time.to_le_bytes());
    entry[24..26].copy_from_slice(&time.date.to_le_bytes());
    entry[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    entry[28..32].copy_from_slice(&size.to_le_bytes());
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_unix_time_to_dos() {
        // 2026-12-19 13:45:30 UTC
        let time = DosTime::from_unix(1_797_687_930);
        assert_eq!(time.date >> 9, 46);
        assert_eq!((time.date >> 5) & 0x0f, 12);
        assert_eq!(time.date & 0x1f, 19);
        assert_eq!((time.time >> 11, (time.time >> 5) & 0x3f, time.time & 0x1f), (13, 45, 15));
    }

    #[test]
    fn splits_cluster_into_high_and_low_word() {
        let entry = short_entry(b"FILE    TXT", ATTR_ARCHIVE, 0, 0x0012_3456, 99, DosTime { date: 0, time: 0 });
        assert_eq!(&entry[20..22], &[0x12, 0x00]);
        assert_eq!(&entry[26..28], &[0x56, 0x34]);
        assert_eq!(&entry[28..32], &99u32.to_le_bytes());
    }
}
