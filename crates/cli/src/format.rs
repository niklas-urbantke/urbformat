// SPDX-License-Identifier: GPL-3.0-or-later
//! Formatting helpers for terminal output.

/// Size in decimal units, as printed on drives (1 GB = 1000^3 bytes).
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_decimal_sizes() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1_500_000), "1.5 MB");
        assert_eq!(size(32_015_679_488), "32.0 GB");
        assert_eq!(size(2_000_000_000_000), "2.0 TB");
    }
}
