// SPDX-License-Identifier: GPL-3.0-or-later
//! Bad block check before writing, as Rufus offers it in the advanced
//! format options. Errors stop the write with an explanation.

use urbformat_core::progress::CancelToken;
use urbformat_core::surface::SurfaceReport;
use urbformat_jobs::{CheckJob, JobError, JobProgress};

/// Runs the check and turns found errors into a message for the user.
pub fn run_before_write(job: &CheckJob, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> Result<(), JobError> {
    let report = urbformat_jobs::run_check(job, cancel, on_progress)?;
    match problem(&report) {
        Some(message) => Err(JobError::Refused(message)),
        None => Ok(()),
    }
}

fn problem(report: &SurfaceReport) -> Option<String> {
    if let Some(usable) = report.usable_size {
        return Some(format!(
            "Das Laufwerk ist vermutlich gefälscht: Nutzbar sind nur etwa {} statt der angegebenen Größe. \
             Es wurde nichts geschrieben.",
            size(usable)
        ));
    }
    if report.bad_sectors > 0 {
        let first = report.first_bad.map(|offset| format!(", der erste bei {}", size(offset))).unwrap_or_default();
        return Some(format!(
            "Die Prüfung hat {} defekte Sektoren gefunden{first}. Es wurde nichts geschrieben.",
            report.bad_sectors
        ));
    }
    None
}

/// Size with a decimal unit and German decimal comma, e.g. "7,9 GB".
fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let text = if unit == 0 { format!("{bytes}") } else { format!("{value:.1}").replace('.', ",") };
    format!("{text} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_fake_and_bad_drives() {
        let healthy = SurfaceReport { tested: 1000, passes: 1, ..Default::default() };
        assert_eq!(problem(&healthy), None);
        let bad = SurfaceReport { bad_sectors: 3, first_bad: Some(1_500_000), ..healthy.clone() };
        assert_eq!(
            problem(&bad).unwrap(),
            "Die Prüfung hat 3 defekte Sektoren gefunden, der erste bei 1,5 MB. Es wurde nichts geschrieben."
        );
        let fake = SurfaceReport { usable_size: Some(7_900_000_000), ..bad };
        assert!(problem(&fake).unwrap().contains("etwa 7,9 GB"));
        assert_eq!(size(512), "512 B");
    }
}
