// SPDX-License-Identifier: GPL-3.0-or-later
// Dünne Schicht über die Tauri-Brücke, damit der Rest der Oberfläche
// nichts von Tauri wissen muss.

const { invoke } = window.__TAURI__.core;
const { open, save } = window.__TAURI__.dialog;
const { getCurrentWindow } = window.__TAURI__.window;
const { listen } = window.__TAURI__.event;

export function initialImage() {
  return invoke("initial_image");
}

export function listDevices(includeFixed) {
  return invoke("list_devices", { includeFixed });
}

export function inspectImage(path) {
  return invoke("inspect_image", { path });
}

/** { uefi, biosUnsupported, biosByFileSystem, ... }: wie ein Stick im ISO-Modus startet. */
export function isoBootSupport(path) {
  return invoke("iso_boot_support", { path });
}

/** Name des angemeldeten Benutzers, Vorschlag für das lokale Windows-Konto. */
export function userName() {
  return invoke("user_name");
}

export function hashImage(path) {
  return invoke("hash_image", { path });
}

export async function chooseImage() {
  const selected = await open({
    multiple: false,
    directory: false,
    filters: [
      { name: "Images", extensions: ["iso", "img", "bin", "raw", "gz", "xz", "bz2", "zst", "zip", "vhd", "vhdx"] },
      { name: "Alle Dateien", extensions: ["*"] },
    ],
  });
  return typeof selected === "string" ? selected : null;
}

/** Zieldatei einer Sicherung; .vhdx ergibt ein VHDX, .vhd ein VHD, alles andere ein Roh-Image. */
export async function chooseBackupFile(defaultName) {
  const selected = await save({
    defaultPath: defaultName,
    filters: [
      { name: "VHDX (ohne leere Bereiche, Windows bindet es direkt ein)", extensions: ["vhdx"] },
      { name: "VHD (Windows bindet es direkt ein)", extensions: ["vhd"] },
      { name: "Roh-Image", extensions: ["img"] },
    ],
  });
  return typeof selected === "string" ? selected : null;
}

export function closeWindow() {
  return getCurrentWindow().close();
}

export function minimizeWindow() {
  return getCurrentWindow().minimize();
}

export function toggleMaximizeWindow() {
  return getCurrentWindow().toggleMaximize();
}

/** direction: "North", "SouthEast" usw., wie Tauri sie erwartet. */
export function startResizeWindow(direction) {
  return getCurrentWindow().startResizeDragging(direction);
}

/** request: { devicePath, imagePath (null beim Formatieren), verify, includeFixed, mode, scheme, label, badBlockPasses } */
export function startWrite(request) {
  return invoke("start_write", { request });
}

export function cancelWrite() {
  return invoke("cancel_write");
}

export function onWriteProgress(handler) {
  return listen("write-progress", (event) => handler(event.payload));
}

export function onWriteFinished(handler) {
  return listen("write-finished", (event) => handler(event.payload));
}
