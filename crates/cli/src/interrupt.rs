// SPDX-License-Identifier: GPL-3.0-or-later
//! Strg+C bricht den laufenden Vorgang geordnet ab: Der Job sieht das
//! Abbruchsignal beim nächsten Block, schließt das Laufwerk und meldet sich
//! zurück. Ein zweites Strg+C beendet sofort, falls etwas hängt.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use urbformat_core::progress::CancelToken;

/// Exit code of programs ended by SIGINT (128 + 2), also used on Windows.
pub const EXIT_INTERRUPTED: u8 = 130;

static TOKEN: OnceLock<CancelToken> = OnceLock::new();

/// The token all jobs of this process share. Installs the handler on first use.
pub fn cancel_token() -> CancelToken {
    TOKEN
        .get_or_init(|| {
            let token = CancelToken::new();
            let handler_token = token.clone();
            let pressed = AtomicBool::new(false);
            // Ohne Handler bleibt das Standardverhalten (sofortiges Ende), das ist hinnehmbar.
            let _ = ctrlc::set_handler(move || {
                if pressed.swap(true, Ordering::Relaxed) {
                    std::process::exit(i32::from(EXIT_INTERRUPTED));
                }
                eprintln!("\nCancelling, press Ctrl+C again to quit at once.");
                handler_token.cancel();
            });
            token
        })
        .clone()
}

/// Whether the user asked to cancel.
pub fn was_interrupted() -> bool {
    TOKEN.get().is_some_and(CancelToken::is_cancelled)
}
