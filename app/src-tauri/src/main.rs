// SPDX-License-Identifier: GPL-3.0-or-later
// Unter Windows kein zusätzliches Konsolenfenster öffnen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::list_devices,
            commands::inspect_image,
            commands::hash_image,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start urbformat");
}
