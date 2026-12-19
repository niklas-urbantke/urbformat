// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing from the interface. The job runs in its own thread and reports
//! through events, so the window stays responsive and can cancel it.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use urbformat_core::progress::CancelToken;
use urbformat_jobs::{DdJob, JobProgress, Target};

use super::CommandResult;

/// At most this many progress events per second reach the interface.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct WriteState {
    running: Mutex<Option<CancelToken>>,
}

#[derive(Clone, Serialize)]
struct Finished {
    ok: bool,
    cancelled: bool,
    written: u64,
    message: String,
}

#[tauri::command]
pub fn start_write(
    app: AppHandle,
    state: State<'_, WriteState>,
    device_path: PathBuf,
    image_path: PathBuf,
    verify: bool,
    include_fixed: bool,
) -> CommandResult<()> {
    let mut running = state.running.lock().map_err(|e| e.to_string())?;
    if running.is_some() {
        return Err("Es läuft bereits ein Schreibvorgang.".into());
    }
    let device = urbformat_platform::list_devices()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|d| d.path == device_path)
        .ok_or_else(|| format!("Das Laufwerk {} ist nicht mehr vorhanden.", device_path.display()))?;

    let cancel = CancelToken::new();
    *running = Some(cancel.clone());
    let job = DdJob { image: image_path, target: Target::Device(device), verify, include_fixed, force: false };

    std::thread::spawn(move || {
        let mut last_emit: Option<(Instant, JobProgress)> = None;
        let result = urbformat_jobs::run_dd(&job, &cancel, &mut |progress| {
            // Phasenwechsel immer melden, innerhalb einer Phase gedrosselt.
            let due = last_emit.is_none_or(|(time, last)| last.phase != progress.phase || time.elapsed() >= PROGRESS_INTERVAL);
            if due {
                let _ = app.emit("write-progress", progress);
                last_emit = Some((Instant::now(), progress));
            }
        });
        let finished = match result {
            Ok(written) => Finished { ok: true, cancelled: false, written, message: String::new() },
            Err(error) => Finished { ok: false, cancelled: error.is_cancelled(), written: 0, message: error.to_string() },
        };
        if let Ok(mut running) = app.state::<WriteState>().running.lock() {
            running.take();
        }
        let _ = app.emit("write-finished", finished);
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_write(state: State<'_, WriteState>) -> CommandResult<()> {
    if let Some(cancel) = state.running.lock().map_err(|e| e.to_string())?.as_ref() {
        cancel.cancel();
    }
    Ok(())
}
