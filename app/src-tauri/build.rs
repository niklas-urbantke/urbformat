// SPDX-License-Identifier: GPL-3.0-or-later
//
// Eigenes Windows-Manifest: Physische Laufwerke lassen sich unter Windows nur
// mit Administratorrechten beschreiben, deshalb requireAdministrator. Common
// Controls 6 braucht Tauri für seine Dialoge. Das Manifest selbst bleibt ohne
// Kommentare, weil der Side-by-Side-Lader von Windows dabei empfindlich ist.
fn main() {
    let windows = tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows-app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)).expect("failed to run tauri-build");
}
