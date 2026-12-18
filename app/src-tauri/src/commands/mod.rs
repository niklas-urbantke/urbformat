// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands the web frontend can call. They only translate between the
//! frontend and the core; no logic of their own lives here.

use std::path::PathBuf;

use urbformat_core::hash::{self, HashAlgorithm, HashResult};
use urbformat_core::image::{self, ImageInfo};
use urbformat_core::progress::CancelToken;
use urbformat_platform::Device;

/// Errors cross the bridge as plain text.
type CommandResult<T> = Result<T, String>;

#[tauri::command]
pub fn list_devices(include_fixed: bool) -> CommandResult<Vec<Device>> {
    urbformat_platform::list_candidates(include_fixed).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn inspect_image(path: PathBuf) -> CommandResult<ImageInfo> {
    image::inspect(&path).map_err(|e| e.to_string())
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
