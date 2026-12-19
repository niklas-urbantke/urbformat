// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands the web frontend can call. They only translate between the
//! frontend and the core; no logic of their own lives here.

mod check;
pub mod write;

use std::path::PathBuf;

use urbformat_core::hash::{self, HashAlgorithm, HashResult};
use urbformat_core::image::{self, ImageInfo};
use urbformat_core::progress::CancelToken;
use urbformat_platform::Device;

/// Errors cross the bridge as plain text.
pub(crate) type CommandResult<T> = Result<T, String>;

/// Image passed on the command line, e.g. via "Open with" in the file manager.
#[tauri::command]
pub fn initial_image() -> Option<PathBuf> {
    std::env::args_os().nth(1).map(PathBuf::from).filter(|path| path.is_file())
}

/// Name of the signed-in user, proposed for the local Windows account.
#[tauri::command]
pub fn user_name() -> Option<String> {
    ["USER", "USERNAME", "LOGNAME"].iter().find_map(|key| std::env::var(key).ok()).filter(|name| !name.is_empty())
}

#[tauri::command]
pub fn list_devices(include_fixed: bool) -> CommandResult<Vec<Device>> {
    urbformat_platform::list_candidates(include_fixed).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn inspect_image(path: PathBuf) -> CommandResult<ImageInfo> {
    image::inspect(&path).map_err(|e| e.to_string())
}

/// How the stick boots in ISO mode (BIOS and/or UEFI). Reads the ISO's
/// directory tree, so it runs off the UI thread.
#[tauri::command]
pub async fn iso_boot_support(path: PathBuf) -> CommandResult<urbformat_jobs::IsoBootSupport> {
    tauri::async_runtime::spawn_blocking(move || urbformat_jobs::iso_boot_support(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Hashing a large ISO takes a while, so it runs off the UI thread.
#[tauri::command]
pub async fn hash_image(path: PathBuf) -> CommandResult<Vec<HashResult>> {
    tauri::async_runtime::spawn_blocking(move || {
        hash::hash_file(&path, &HashAlgorithm::ALL, &CancelToken::new(), &mut |_| {})
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
