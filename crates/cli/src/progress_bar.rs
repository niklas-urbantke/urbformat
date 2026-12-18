// SPDX-License-Identifier: GPL-3.0-or-later
//! Single-line progress display on stderr.

use std::io::Write;
use std::time::{Duration, Instant};

use urbformat_core::progress::Progress;

use crate::format;

const REFRESH: Duration = Duration::from_millis(200);

pub struct ProgressBar {
    label: &'static str,
    started: Instant,
    last_draw: Option<Instant>,
}

impl ProgressBar {
    pub fn new(label: &'static str) -> Self {
        Self { label, started: Instant::now(), last_draw: None }
    }

    pub fn update(&mut self, progress: Progress) {
        let now = Instant::now();
        if self.last_draw.is_some_and(|last| now - last < REFRESH) {
            return;
        }
        self.last_draw = Some(now);
        let elapsed = (now - self.started).as_secs_f64().max(0.001);
        let speed = format::size((progress.done as f64 / elapsed) as u64);
        let line = match progress.fraction() {
            Some(fraction) => format!("{}: {:5.1} %  {speed}/s", self.label, fraction * 100.0),
            None => format!("{}: {}  {speed}/s", self.label, format::size(progress.done)),
        };
        eprint!("\r{line:<60}");
        let _ = std::io::stderr().flush();
    }

    pub fn finish(self) {
        let seconds = self.started.elapsed().as_secs_f64();
        eprintln!("\r{:<60}", format!("{}: done in {seconds:.1} s", self.label));
    }
}
