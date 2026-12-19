// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing from the interface. The job runs in its own thread and reports
//! through events, so the window stays responsive and can cancel it.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use urbformat_core::partition::PartitionScheme;
use urbformat_core::progress::CancelToken;
use urbformat_core::windows::unattend::WindowsOptions;
use urbformat_jobs::{BackupFormat, BackupJob, CheckJob, DdJob, FileSystem, FormatBoot, FormatJob, IsoJob, JobProgress, Target};

use super::CommandResult;

/// At most this many progress events per second reach the interface.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct WriteState {
    running: Mutex<Option<CancelToken>>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Dd,
    Iso,
    Format,
    /// Format and install FreeDOS.
    Freedos,
    /// Format and install the UEFI shell.
    UefiShell,
    /// Format and install Grub4DOS.
    Grub4Dos,
    /// Save the drive into the file given as image path.
    Backup,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteRequest {
    device_path: PathBuf,
    /// Missing when the drive is only formatted.
    image_path: Option<PathBuf>,
    verify: bool,
    include_fixed: bool,
    mode: Mode,
    scheme: PartitionScheme,
    label: Option<String>,
    /// File system in ISO mode, chosen from the ISO if missing.
    #[serde(default)]
    file_system: Option<FileSystem>,
    /// Choices for Windows Setup on Windows media.
    #[serde(default)]
    windows: WindowsOptions,
    /// Size of the persistence partition in bytes for Linux live systems.
    #[serde(default)]
    persistence: Option<u64>,
    /// Bad block check before writing: number of passes, 0 for none.
    #[serde(default)]
    bad_block_passes: u32,
    /// Language of the interface, picks the FreeDOS keyboard layout.
    #[serde(default)]
    language: Option<String>,
}

#[derive(Clone, Serialize)]
struct Finished {
    ok: bool,
    cancelled: bool,
    written: u64,
    message: String,
    /// Hinweis trotz Erfolg, z. B. wenn das ISO keinen UEFI-Bootloader hat.
    warning: Option<String>,
}

enum Job {
    Dd(DdJob),
    Iso(IsoJob),
    Format(FormatJob),
    Backup(BackupJob),
}

impl Job {
    fn run(&self, cancel: &CancelToken, on_progress: &mut dyn FnMut(JobProgress)) -> urbformat_jobs::Result<(u64, Option<String>)> {
        match self {
            Job::Dd(job) => urbformat_jobs::run_dd(job, cancel, on_progress).map(|written| (written, None)),
            Job::Iso(job) => {
                let report = urbformat_jobs::run_iso(job, cancel, on_progress)?;
                // Ohne UEFI-Bootloader startet der Stick nur per BIOS, und auch das nur mit ISOLINUX.
                let warning = match (report.uefi_bootable, report.bios_unsupported.is_some()) {
                    (true, _) => None,
                    (false, false) => Some("Das ISO enthält keinen UEFI-Bootloader, der Stick startet nur per BIOS.".to_string()),
                    (false, true) => Some("Das ISO enthält keinen UEFI-Bootloader, der Stick startet vermutlich nicht.".to_string()),
                };
                Ok((report.written, warning))
            }
            Job::Format(job) => urbformat_jobs::run_format(job, cancel, on_progress).map(|_| (0, None)),
            Job::Backup(job) => urbformat_jobs::run_backup(job, cancel, on_progress).map(|saved| (saved, None)),
        }
    }
}

#[tauri::command]
pub fn start_write(app: AppHandle, state: State<'_, WriteState>, request: WriteRequest) -> CommandResult<()> {
    let mut running = state.running.lock().map_err(|e| e.to_string())?;
    if running.is_some() {
        return Err("Es läuft bereits ein Schreibvorgang.".into());
    }
    let device = urbformat_platform::list_devices()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|d| d.path == request.device_path)
        .ok_or_else(|| format!("Das Laufwerk {} ist nicht mehr vorhanden.", request.device_path.display()))?;

    let target = Target::Device(device.clone());
    // Die Blockprüfung überschreibt das Laufwerk, beim Sichern wäre das fatal.
    let wants_check = request.bad_block_passes > 0 && !matches!(request.mode, Mode::Backup);
    let check = wants_check.then(|| CheckJob {
        target: target.clone(),
        passes: request.bad_block_passes,
        length: None,
        include_fixed: request.include_fixed,
    });
    let image = match (request.mode, request.image_path) {
        (Mode::Format | Mode::Freedos | Mode::UefiShell | Mode::Grub4Dos, _) => PathBuf::new(),
        (_, Some(path)) => path,
        (Mode::Backup, None) => return Err("Es ist keine Zieldatei für die Sicherung gewählt.".into()),
        (_, None) => return Err("Es ist kein Image ausgewählt.".into()),
    };
    let cancel = CancelToken::new();
    *running = Some(cancel.clone());
    let job = match request.mode {
        Mode::Format | Mode::Freedos | Mode::UefiShell | Mode::Grub4Dos => Job::Format(FormatJob {
            target,
            scheme: request.scheme,
            label: request.label.unwrap_or_else(|| "USB".into()),
            // FreeDOS und die Shell starten nur von FAT, Grub4DOS auch von NTFS.
            file_system: match request.mode {
                Mode::Format | Mode::Grub4Dos => request.file_system.unwrap_or(FileSystem::Fat32),
                _ => FileSystem::Fat32,
            },
            include_fixed: request.include_fixed,
            file_size: None,
            boot: match request.mode {
                Mode::Freedos => FormatBoot::FreeDos {
                    keyboard: request
                        .language
                        .as_deref()
                        .and_then(urbformat_core::freedos::keyboard_layout)
                        .map(str::to_string),
                },
                Mode::UefiShell => FormatBoot::UefiShell,
                Mode::Grub4Dos => FormatBoot::Grub4Dos,
                _ => FormatBoot::None,
            },
        }),
        Mode::Dd => Job::Dd(DdJob {
            image,
            target,
            verify: request.verify,
            include_fixed: request.include_fixed,
            force: false,
        }),
        Mode::Backup => Job::Backup(BackupJob { device, format: BackupFormat::from_path(&image), output: image, length: None }),
        Mode::Iso => Job::Iso(IsoJob {
            image,
            target,
            scheme: request.scheme,
            file_system: request.file_system,
            label: request.label,
            verify: request.verify,
            include_fixed: request.include_fixed,
            file_size: None,
            windows: request.windows,
            persistence: request.persistence,
        }),
    };

    std::thread::spawn(move || {
        let mut last_emit: Option<(Instant, JobProgress)> = None;
        let mut report = |progress: JobProgress| {
            // Phasenwechsel immer melden, innerhalb einer Phase gedrosselt.
            let due = last_emit.is_none_or(|(time, last)| last.phase != progress.phase || time.elapsed() >= PROGRESS_INTERVAL);
            if due {
                let _ = app.emit("write-progress", progress);
                last_emit = Some((Instant::now(), progress));
            }
        };
        let result = match &check {
            Some(check) => super::check::run_before_write(check, &cancel, &mut report),
            None => Ok(()),
        }
        .and_then(|()| job.run(&cancel, &mut report));
        let finished = match result {
            Ok((written, warning)) => Finished { ok: true, cancelled: false, written, message: String::new(), warning },
            Err(error) => Finished {
                ok: false,
                cancelled: error.is_cancelled(),
                written: 0,
                message: error.to_string(),
                warning: None,
            },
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
