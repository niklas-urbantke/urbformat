// SPDX-License-Identifier: GPL-3.0-or-later
// Unter Windows kein zusätzliches Konsolenfenster öffnen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::write::WriteState::default())
        .invoke_handler(tauri::generate_handler![
            commands::initial_image,
            commands::list_devices,
            commands::inspect_image,
            commands::iso_boot_support,
            commands::user_name,
            commands::hash_image,
            commands::write::start_write,
            commands::write::cancel_write,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start urbformat");
}
