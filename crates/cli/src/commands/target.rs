// SPDX-License-Identifier: GPL-3.0-or-later
//! Picking and confirming the write target, shared by write and format.

use std::io::{self, BufRead, Write};
use std::path::Path;

use urbformat_jobs::Target;
use urbformat_platform::Device;

use crate::format;

/// Drive or image file. For drives the user confirms with YES, unless
/// `yes` is set. Drives that may not be written are passed on unconfirmed:
/// the job refuses them with a clear reason.
pub fn resolve(path: &Path, include_fixed: bool, yes: bool) -> super::Result<Target> {
    if !is_device_path(path) {
        return Ok(Target::File(path.to_path_buf()));
    }
    let device = urbformat_platform::list_devices()?
        .into_iter()
        .find(|d| d.path == path)
        .ok_or_else(|| format!("{} is not a known drive", path.display()))?;
    if device.is_candidate(include_fixed) && !yes && !confirm(&device)? {
        return Err("cancelled".into());
    }
    Ok(Target::Device(device))
}

pub fn name(target: &Target) -> String {
    match target {
        Target::Device(device) => device.display_name(),
        Target::File(path) => path.display().to_string(),
    }
}

fn confirm(device: &Device) -> io::Result<bool> {
    eprintln!("All data on {} ({}) will be destroyed.", device.display_name(), format::size(device.size));
    for mountpoint in &device.mountpoints {
        eprintln!("  mounted at {}", mountpoint.display());
    }
    eprint!("Type YES to continue: ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    Ok(answer.trim() == "YES")
}

/// Drive paths are recognised by their prefix, everything else is a file.
fn is_device_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with("/dev/") || text.starts_with(r"\\.\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_drive_paths() {
        assert!(is_device_path(Path::new("/dev/sdb")));
        assert!(is_device_path(Path::new(r"\\.\PhysicalDrive2")));
        assert!(!is_device_path(Path::new("out.img")));
        assert!(!is_device_path(Path::new("/home/user/dev/out.img")));
    }
}
