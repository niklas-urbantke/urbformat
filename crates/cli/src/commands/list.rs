// SPDX-License-Identifier: GPL-3.0-or-later

use urbformat_platform::Device;

use crate::format;

pub fn run(all: bool) -> super::Result {
    let devices: Vec<Device> = urbformat_platform::list_devices()?
        .into_iter()
        .filter(|device| all || device.is_candidate(false))
        .collect();
    if devices.is_empty() {
        println!("No removable drives found.");
        return Ok(());
    }
    println!("{:<16} {:>9}  {:<6} NAME", "PATH", "SIZE", "BUS");
    for device in &devices {
        let mut notes = Vec::new();
        if device.is_system {
            notes.push("system drive");
        } else if !device.is_candidate(false) {
            notes.push("fixed or external hard disk");
        }
        if !device.mountpoints.is_empty() {
            notes.push("mounted");
        }
        let notes = if notes.is_empty() { String::new() } else { format!("  [{}]", notes.join(", ")) };
        let name = [device.vendor.as_str(), device.model.as_str()].join(" ");
        println!(
            "{:<16} {:>9}  {:<6} {}{notes}",
            device.path.display(),
            format::size(device.size),
            format!("{:?}", device.bus),
            name.trim()
        );
    }
    Ok(())
}
