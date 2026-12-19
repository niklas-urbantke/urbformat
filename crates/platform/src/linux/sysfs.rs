// SPDX-License-Identifier: GPL-3.0-or-later
//! Builds the drive list from /sys/block.
//!
//! The scan is a pure function of the sysfs tree and the mount tables, so the
//! tests can run it against a fake tree in a temporary directory.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::mounts::Mount;
use crate::{Bus, Device};

/// Mount points that belong to the running system.
const SYSTEM_MOUNTPOINTS: [&str; 10] =
    ["/", "/boot", "/boot/efi", "/efi", "/home", "/usr", "/var", "/opt", "/srv", "/nix"];

/// Virtual or optical block devices that are never write targets.
const IGNORED_PREFIXES: [&str; 9] = ["loop", "ram", "zram", "dm-", "md", "sr", "nbd", "fd", "zd"];

pub fn scan(
    sys_block: &Path,
    mounts: &[Mount],
    swaps: &[String],
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Vec<Device> {
    let names_by_number = device_numbers(sys_block);
    let mut mountpoints_by_name: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for mount in mounts {
        let name = names_by_number
            .get(&mount.major_minor)
            .cloned()
            .or_else(|| resolve(&mount.source));
        if let Some(name) = name {
            mountpoints_by_name.entry(name).or_default().push(mount.mountpoint.clone());
        }
    }
    let swap_names: HashSet<String> = swaps.iter().filter_map(|swap| resolve(swap)).collect();

    let mut devices: Vec<Device> = list_dir(sys_block)
        .into_iter()
        .filter(|name| !IGNORED_PREFIXES.iter().any(|prefix| name.starts_with(prefix)))
        .filter(|name| sys_block.join(name).join("device").exists())
        .map(|name| {
            let related = related_names(sys_block, &name);
            let mut mountpoints: Vec<PathBuf> = related
                .iter()
                .filter_map(|n| mountpoints_by_name.get(n))
                .flatten()
                .cloned()
                .collect();
            mountpoints.sort();
            mountpoints.dedup();
            let is_system = related.iter().any(|n| swap_names.contains(n))
                || mountpoints.iter().any(|m| SYSTEM_MOUNTPOINTS.iter().any(|s| m == Path::new(s)));
            read_device(sys_block, &name, mountpoints, is_system)
        })
        .collect();
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    devices
}

fn read_device(sys_block: &Path, name: &str, mountpoints: Vec<PathBuf>, is_system: bool) -> Device {
    let dir = sys_block.join(name);
    let sectors: u64 = read_trimmed(&dir.join("size")).parse().unwrap_or(0);
    let serial = [dir.join("device/serial"), dir.join("device/wwid")]
        .iter()
        .map(|path| read_trimmed(path))
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    Device {
        path: PathBuf::from("/dev").join(name),
        vendor: read_trimmed(&dir.join("device/vendor")),
        model: read_trimmed(&dir.join("device/model")),
        serial,
        // sysfs zählt immer in 512-Byte-Einheiten, unabhängig von der echten Sektorgröße.
        size: sectors * 512,
        sector_size: read_trimmed(&dir.join("queue/logical_block_size")).parse().unwrap_or(512),
        removable: read_trimmed(&dir.join("removable")) == "1",
        bus: detect_bus(&dir),
        mountpoints,
        is_system,
    }
}

/// The entries in /sys/block are links into the device tree. The link target
/// shows how the drive is attached, e.g. `.../usb2/2-1/...`.
fn detect_bus(dir: &Path) -> Bus {
    let target = fs::read_link(dir).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
    if target.contains("/usb") {
        Bus::Usb
    } else if target.contains("/mmc") {
        Bus::Mmc
    } else if target.contains("/nvme") {
        Bus::Nvme
    } else if target.contains("/ata") {
        Bus::Sata
    } else {
        Bus::Other
    }
}

/// Kernel names of the drive, its partitions and everything stacked on top
/// (LUKS, LVM), found via the `holders` directories.
fn related_names(sys_block: &Path, disk: &str) -> Vec<String> {
    let mut names = vec![disk.to_string()];
    let mut queue: Vec<PathBuf> = vec![sys_block.join(disk)];
    queue.extend(partitions(sys_block, disk).into_iter().map(|p| {
        names.push(p.clone());
        sys_block.join(disk).join(p)
    }));
    let mut seen: HashSet<String> = names.iter().cloned().collect();
    while let Some(dir) = queue.pop() {
        for holder in list_dir(&dir.join("holders")) {
            if seen.insert(holder.clone()) {
                names.push(holder.clone());
                queue.push(sys_block.join(&holder));
            }
        }
    }
    names
}

pub fn partitions(sys_block: &Path, disk: &str) -> Vec<String> {
    let dir = sys_block.join(disk);
    list_dir(&dir).into_iter().filter(|entry| dir.join(entry).join("partition").exists()).collect()
}

/// Maps "major:minor" to the kernel name for all drives and partitions.
fn device_numbers(sys_block: &Path) -> HashMap<String, String> {
    let mut numbers = HashMap::new();
    for disk in list_dir(sys_block) {
        let number = read_trimmed(&sys_block.join(&disk).join("dev"));
        if !number.is_empty() {
            numbers.insert(number, disk.clone());
        }
        for partition in partitions(sys_block, &disk) {
            let number = read_trimmed(&sys_block.join(&disk).join(&partition).join("dev"));
            if !number.is_empty() {
                numbers.insert(number, partition);
            }
        }
    }
    numbers
}

fn list_dir(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn read_trimmed(path: &Path) -> String {
    fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// Minimal fake of /sys with one NVMe system disk and one USB stick.
    struct FakeSys {
        root: tempfile::TempDir,
    }

    impl FakeSys {
        fn new() -> Self {
            let fake = Self { root: tempfile::tempdir().unwrap() };
            fs::create_dir_all(fake.block()).unwrap();
            fake
        }

        fn block(&self) -> PathBuf {
            self.root.path().join("block")
        }

        fn write(&self, path: &str, value: &str) {
            let path = self.root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value).unwrap();
        }

        /// Creates the device directory under `devices/<bus_path>` and links it into block/.
        fn disk(&self, name: &str, bus_path: &str, number: &str, removable: bool, sectors: u64) {
            let device_dir = format!("devices/{bus_path}/{name}");
            self.write(&format!("{device_dir}/dev"), number);
            self.write(&format!("{device_dir}/size"), &sectors.to_string());
            self.write(&format!("{device_dir}/removable"), if removable { "1" } else { "0" });
            self.write(&format!("{device_dir}/device/model"), &format!("Model {name}\n"));
            self.write(&format!("{device_dir}/device/vendor"), "Vendor  \n");
            self.write(&format!("{device_dir}/queue/logical_block_size"), "512");
            symlink(self.root.path().join(device_dir), self.block().join(name)).unwrap();
        }

        fn partition(&self, disk: &str, name: &str, number: &str) {
            let dir = fs::canonicalize(self.block().join(disk)).unwrap().join(name);
            fs::create_dir_all(dir.join("holders")).unwrap();
            fs::write(dir.join("partition"), "1").unwrap();
            fs::write(dir.join("dev"), number).unwrap();
        }

        /// Registers `holder` (e.g. a LUKS mapping) on top of `disk/partition`.
        fn holder(&self, disk: &str, partition: &str, holder: &str, number: &str) {
            let holders = fs::canonicalize(self.block().join(disk)).unwrap().join(partition).join("holders");
            fs::create_dir_all(&holders).unwrap();
            let holder_dir = self.root.path().join("devices/virtual").join(holder);
            fs::create_dir_all(holder_dir.join("holders")).unwrap();
            fs::write(holder_dir.join("dev"), number).unwrap();
            symlink(&holder_dir, self.block().join(holder)).unwrap();
            symlink(&holder_dir, holders.join(holder)).unwrap();
        }
    }

    fn mount(number: &str, mountpoint: &str, source: &str) -> Mount {
        Mount { major_minor: number.into(), mountpoint: mountpoint.into(), source: source.into() }
    }

    fn basename(source: &str) -> Option<String> {
        source.strip_prefix("/dev/").map(|s| s.trim_start_matches("mapper/").to_string())
    }

    fn setup() -> FakeSys {
        let fake = FakeSys::new();
        fake.disk("nvme0n1", "pci0000:00/0000:00:01.0/nvme/nvme0", "259:0", false, 1_000_000_000);
        fake.partition("nvme0n1", "nvme0n1p1", "259:1");
        fake.partition("nvme0n1", "nvme0n1p2", "259:2");
        fake.disk("sdb", "pci0000:00/0000:00:14.0/usb2/2-1/host6/target6:0:0/6:0:0:0/block", "8:16", true, 62_500_000);
        fake.partition("sdb", "sdb1", "8:17");
        fake.disk("loop0", "virtual/block", "7:0", false, 1000);
        fake
    }

    #[test]
    fn finds_usb_stick_and_marks_system_disk() {
        let fake = setup();
        let mounts = [
            mount("259:2", "/", "/dev/nvme0n1p2"),
            mount("259:1", "/boot", "/dev/nvme0n1p1"),
            mount("8:17", "/run/media/user/STICK", "/dev/sdb1"),
        ];
        let devices = scan(&fake.block(), &mounts, &[], &basename);
        assert_eq!(devices.len(), 2, "loop devices are ignored");

        let nvme = &devices[0];
        assert_eq!(nvme.path, PathBuf::from("/dev/nvme0n1"));
        assert_eq!(nvme.bus, Bus::Nvme);
        assert!(nvme.is_system);
        assert!(!nvme.is_candidate(true));

        let stick = &devices[1];
        assert_eq!(stick.path, PathBuf::from("/dev/sdb"));
        assert_eq!(stick.bus, Bus::Usb);
        assert_eq!(stick.size, 62_500_000 * 512);
        assert_eq!(stick.vendor, "Vendor");
        assert_eq!(stick.model, "Model sdb");
        assert_eq!(stick.mountpoints, vec![PathBuf::from("/run/media/user/STICK")]);
        assert!(!stick.is_system);
        assert!(stick.is_candidate(false));
    }

    #[test]
    fn root_on_luks_marks_the_underlying_disk_as_system() {
        let fake = setup();
        fake.holder("nvme0n1", "nvme0n1p2", "dm-0", "254:0");
        // Btrfs meldet eine anonyme Gerätenummer, die Zuordnung läuft über die Quelle.
        let mounts = [mount("0:35", "/", "/dev/mapper/dm-0")];
        let devices = scan(&fake.block(), &mounts, &[], &basename);
        assert!(devices[0].is_system);
        assert!(!devices[1].is_system);
    }

    #[test]
    fn active_swap_marks_disk_as_system() {
        let fake = setup();
        let devices = scan(&fake.block(), &[], &["/dev/sdb1".into()], &basename);
        assert!(devices[1].is_system);
    }
}
