// SPDX-License-Identifier: GPL-3.0-or-later
//! Persistence for Linux live systems, as Rufus sets it up: an ext3
//! partition behind the data partition, and a kernel option that tells the
//! live system to use it. Ubuntu and its derivatives (casper) look for the
//! label casper-rw and the option `persistent`, Debian live for the label
//! persistence with a persistence.conf and the option `persistence`.
//!
//! The order of the replacements follows `fix_config` in Rufus src/iso.c.

use std::collections::HashMap;
use std::io::{Read, Seek};

use urbformat_core::iso9660::{Entry, IsoReader, Tree};
use urbformat_core::windows;

use crate::{JobError, Result};

/// Config files larger than this are no boot menus.
const MAX_CONFIG_SIZE: u64 = 1024 * 1024;
const GRUB_CONFIGS: [&str; 2] = ["grub.cfg", "loopback.cfg"];
const SYSLINUX_CONFIGS: [&str; 6] = ["isolinux.cfg", "syslinux.cfg", "extlinux.conf", "txt.cfg", "live.cfg", "menu.cfg"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Persistence {
    /// Ubuntu, Linux Mint and other systems built with casper.
    Casper,
    /// Debian live and derivatives.
    Live,
}

impl Persistence {
    pub fn detect(tree: &Tree) -> Option<Self> {
        if windows::detect(tree).is_some() {
            return None;
        }
        let top_dir = |prefix: &str| {
            tree.entries.iter().any(|e| e.is_dir && e.path.len() == 1 && e.path[0].to_ascii_lowercase().starts_with(prefix))
        };
        if top_dir("casper") {
            Some(Persistence::Casper)
        } else if tree.entries.iter().any(|e| e.is_dir && e.path.len() == 1 && e.path[0].eq_ignore_ascii_case("live")) {
            Some(Persistence::Live)
        } else {
            None
        }
    }

    /// Label of the ext3 partition the live system looks for.
    pub fn label(self) -> &'static str {
        match self {
            Persistence::Casper => "casper-rw",
            Persistence::Live => "persistence",
        }
    }

    /// Files in the root of the ext3 partition.
    pub fn files(self) -> Vec<(&'static str, &'static [u8])> {
        match self {
            Persistence::Casper => Vec::new(),
            // Alles unterhalb von / bleibt über Neustarts erhalten.
            Persistence::Live => vec![("persistence.conf", b"/ union\n")],
        }
    }

    /// Adds the kernel option to one boot menu, `None` if nothing matched.
    fn add_option(self, text: &str, grub: bool) -> Option<String> {
        let kernel_line = if grub { "linux" } else { "append" };
        let attempts: &[(&str, &str, &str)] = match self {
            Persistence::Casper => &[
                (kernel_line, "file=/cdrom/preseed", "persistent file=/cdrom/preseed"),
                (kernel_line, "boot=casper", "boot=casper persistent"),
                ("linux", "/casper/vmlinuz", "/casper/vmlinuz persistent"),
                ("kernel", "/casper/vmlinuz", "/casper/vmlinuz persistent"),
            ],
            Persistence::Live => &[(kernel_line, "boot=live", "boot=live persistence")],
        };
        attempts.iter().find_map(|(token, pattern, replacement)| replace_in_token_lines(text, token, pattern, replacement))
    }
}

/// Replaces `pattern` in every line that starts with `token`, keeping the
/// line endings. `None` if no line changed.
fn replace_in_token_lines(text: &str, token: &str, pattern: &str, replacement: &str) -> Option<String> {
    let mut changed = false;
    let lines: Vec<String> = text
        .split_inclusive('\n')
        .map(|line| {
            let first = line.split_whitespace().next().unwrap_or("");
            if first.eq_ignore_ascii_case(token) && line.contains(pattern) {
                changed = true;
                line.replacen(pattern, replacement, 1)
            } else {
                line.to_string()
            }
        })
        .collect();
    changed.then(|| lines.concat())
}

fn config_kind(entry: &Entry) -> Option<bool> {
    let name = entry.path.last()?.to_ascii_lowercase();
    if entry.is_dir || entry.size > MAX_CONFIG_SIZE {
        return None;
    }
    if GRUB_CONFIGS.contains(&name.as_str()) {
        Some(true)
    } else if SYSLINUX_CONFIGS.contains(&name.as_str()) {
        Some(false)
    } else {
        None
    }
}

/// Adds the kernel option to all boot menus of the ISO, on top of the
/// patches made so far (label changes). Fails if no menu could be changed,
/// the partition would then go unused.
pub fn add_kernel_option<R: Read + Seek>(
    iso: &mut IsoReader<R>,
    tree: &Tree,
    persistence: Persistence,
    patches: &mut HashMap<String, Vec<u8>>,
) -> Result<()> {
    let mut changed = 0;
    for entry in &tree.entries {
        let Some(grub) = config_kind(entry) else { continue };
        let path = entry.path_string();
        let contents = match patches.get(&path) {
            Some(patched) => patched.clone(),
            None => iso.read_file(entry)?,
        };
        if let Some(patched) = persistence.add_option(&String::from_utf8_lossy(&contents), grub) {
            patches.insert(path, patched.into_bytes());
            changed += 1;
        }
    }
    if changed == 0 {
        return Err(JobError::Refused("found no boot menu to add the persistence option to".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_option_like_rufus() {
        let ubuntu = "menuentry \"Try\" {\n\tlinux\t/casper/vmlinuz  file=/cdrom/preseed/ubuntu.seed quiet splash ---\n\tinitrd\t/casper/initrd\n}\n";
        let patched = Persistence::Casper.add_option(ubuntu, true).unwrap();
        assert!(patched.contains("persistent file=/cdrom/preseed/ubuntu.seed"));
        assert!(patched.contains("\tinitrd\t/casper/initrd\n"), "other lines stay");
        // Ubuntu ab 23.04: nur der Kernelpfad.
        let plain = "linux /casper/vmlinuz --- quiet splash\n";
        assert_eq!(Persistence::Casper.add_option(plain, true).unwrap(), "linux /casper/vmlinuz persistent --- quiet splash\n");
        // Linux Mint (SYSLINUX): append mit boot=casper.
        let mint = "label live\n  kernel /casper/vmlinuz\n  append boot=casper initrd=/casper/initrd.lz quiet splash --\n";
        let patched = Persistence::Casper.add_option(mint, false).unwrap();
        assert!(patched.contains("append boot=casper persistent initrd"));
        assert!(patched.contains("  kernel /casper/vmlinuz\n"), "boot=casper wins over the kernel line");
        let debian = "linux /live/vmlinuz boot=live components quiet splash\n";
        assert_eq!(Persistence::Live.add_option(debian, true).unwrap(), "linux /live/vmlinuz boot=live persistence components quiet splash\n");
        assert!(Persistence::Live.add_option("linux /boot/vmlinuz root=/dev/sda1\n", true).is_none());
    }

    #[test]
    fn labels_and_files() {
        assert_eq!(Persistence::Casper.label(), "casper-rw");
        assert!(Persistence::Casper.files().is_empty());
        assert_eq!(Persistence::Live.files()[0].0, "persistence.conf");
    }
}
