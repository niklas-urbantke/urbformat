// SPDX-License-Identifier: GPL-3.0-or-later
//! Parsers for /proc/self/mountinfo and /proc/swaps.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// "major:minor" of the mounted device. Btrfs reports an anonymous
    /// number here, which is why `source` is kept as well.
    pub major_minor: String,
    pub mountpoint: PathBuf,
    pub source: String,
}

pub fn parse_mountinfo(text: &str) -> Vec<Mount> {
    text.lines().filter_map(parse_mountinfo_line).collect()
}

fn parse_mountinfo_line(line: &str) -> Option<Mount> {
    let (left, right) = line.split_once(" - ")?;
    let left: Vec<&str> = left.split(' ').collect();
    let mut right = right.split(' ');
    let _fstype = right.next()?;
    let source = right.next()?;
    Some(Mount {
        major_minor: left.get(2)?.to_string(),
        mountpoint: PathBuf::from(unescape(left.get(4)?)),
        source: unescape(source),
    })
}

/// Swap devices or files, first column of /proc/swaps.
pub fn parse_swaps(text: &str) -> Vec<String> {
    text.lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .map(unescape)
        .collect()
}

/// The kernel writes spaces and some other characters as octal escapes (`\040`).
fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() && bytes[i + 1..i + 4].iter().all(|b| (b'0'..=b'7').contains(b)) {
            let octal = std::str::from_utf8(&bytes[i + 1..i + 4]).unwrap_or("0");
            result.push(u8::from_str_radix(octal, 8).unwrap_or(b'?'));
            i += 4;
        } else {
            result.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&result).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
25 22 259:1 / /boot rw,relatime shared:2 - vfat /dev/nvme0n1p1 rw
40 22 0:35 /@home /home rw shared:3 - btrfs /dev/mapper/home rw
88 22 8:17 / /run/media/user/MY\\040STICK rw,nosuid shared:40 - vfat /dev/sdb1 rw";

    #[test]
    fn parses_mountinfo_with_escaped_spaces() {
        let mounts = parse_mountinfo(MOUNTINFO);
        assert_eq!(mounts.len(), 4);
        assert_eq!(mounts[0].major_minor, "259:2");
        assert_eq!(mounts[0].mountpoint, PathBuf::from("/"));
        assert_eq!(mounts[2].source, "/dev/mapper/home");
        assert_eq!(mounts[3].mountpoint, PathBuf::from("/run/media/user/MY STICK"));
    }

    #[test]
    fn parses_swaps_and_skips_header() {
        let swaps = parse_swaps("Filename Type Size Used Priority\n/dev/nvme0n1p3 partition 8388604 0 -2\n/swapfile file 1024 0 -3\n");
        assert_eq!(swaps, vec!["/dev/nvme0n1p3", "/swapfile"]);
    }
}
