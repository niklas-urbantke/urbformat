// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Bus {
    Usb,
    Mmc,
    Sata,
    Nvme,
    Other,
}

/// A physical drive as seen by the operating system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    /// Path used to open the drive, e.g. `/dev/sdb`.
    pub path: PathBuf,
    pub vendor: String,
    pub model: String,
    pub serial: String,
    pub size: u64,
    pub sector_size: u32,
    pub removable: bool,
    pub bus: Bus,
    /// Mount points of the drive and everything on it.
    pub mountpoints: Vec<PathBuf>,
    /// Holds the running system (root, boot, home, swap, ...).
    pub is_system: bool,
}

impl Device {
    /// Human readable name, e.g. "SanDisk Ultra (/dev/sdb)".
    pub fn display_name(&self) -> String {
        let name = [self.vendor.as_str(), self.model.as_str()]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let name = if name.is_empty() { "Unknown drive".to_string() } else { name };
        format!("{name} ({})", self.path.display())
    }

    /// Whether the drive may be offered as a write target.
    ///
    /// System drives are never allowed. Fixed drives, including external USB
    /// hard disks and SSDs, only on explicit request: they usually hold
    /// backups and are easily picked by mistake. USB sticks and SD cards
    /// report themselves as removable.
    pub fn is_candidate(&self, include_fixed: bool) -> bool {
        if self.is_system || self.size == 0 {
            return false;
        }
        self.removable || self.bus == Bus::Mmc || include_fixed
    }

    /// Same physical drive as `other`, judged by what the hardware reports.
    pub fn same_hardware(&self, other: &Device) -> bool {
        self.path == other.path
            && self.size == other.size
            && self.model == other.model
            && self.serial == other.serial
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn device() -> Device {
        Device {
            path: "/dev/sdb".into(),
            vendor: "SanDisk".into(),
            model: "Ultra".into(),
            serial: "123".into(),
            size: 32_000_000_000,
            sector_size: 512,
            removable: true,
            bus: Bus::Usb,
            mountpoints: vec![],
            is_system: false,
        }
    }

    #[test]
    fn system_drives_are_never_candidates() {
        let system = Device { is_system: true, ..device() };
        assert!(!system.is_candidate(true));
    }

    #[test]
    fn fixed_drives_need_explicit_opt_in() {
        let fixed = Device { removable: false, bus: Bus::Sata, ..device() };
        assert!(!fixed.is_candidate(false));
        assert!(fixed.is_candidate(true));
    }

    #[test]
    fn external_usb_disks_need_explicit_opt_in() {
        let usb_disk = Device { removable: false, size: 8_000_000_000_000, ..device() };
        assert!(!usb_disk.is_candidate(false));
        assert!(usb_disk.is_candidate(true));
    }

    #[test]
    fn sd_cards_are_candidates() {
        let card = Device { removable: false, bus: Bus::Mmc, ..device() };
        assert!(card.is_candidate(false));
    }

    #[test]
    fn empty_card_readers_are_not_candidates() {
        assert!(!Device { size: 0, ..device() }.is_candidate(true));
    }

    #[test]
    fn display_name_skips_missing_parts() {
        assert_eq!(device().display_name(), "SanDisk Ultra (/dev/sdb)");
        let anonymous = Device { vendor: String::new(), model: String::new(), ..device() };
        assert_eq!(anonymous.display_name(), "Unknown drive (/dev/sdb)");
    }

    #[test]
    fn swapped_stick_is_not_the_same_hardware() {
        let other = Device { serial: "999".into(), ..device() };
        assert!(!device().same_hardware(&other));
        assert!(device().same_hardware(&device()));
    }
}
