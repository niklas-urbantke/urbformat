// SPDX-License-Identifier: GPL-3.0-or-later
// Eigene Titelleiste: Plattform erkennen und Fensterknöpfe verdrahten.

import { closeWindow, minimizeWindow, startResizeWindow, toggleMaximizeWindow } from "./api.js";

/** Kanten und Ecken zum Größerziehen, Klasse und Richtung für Tauri. */
const RESIZE_EDGES = [
  ["n", "North"],
  ["s", "South"],
  ["e", "East"],
  ["w", "West"],
  ["ne", "NorthEast"],
  ["nw", "NorthWest"],
  ["se", "SouthEast"],
  ["sw", "SouthWest"],
];

/** Unter Linux zieht der Fenstermanager um ein rahmenloses Fenster keine
    Kanten, deshalb liegen unsichtbare Griffe am Rand. Windows und macOS
    bringen das selbst mit. */
function addResizeHandles() {
  for (const [edge, direction] of RESIZE_EDGES) {
    const handle = document.createElement("div");
    handle.className = `resize-handle resize-handle--${edge}`;
    handle.addEventListener("mousedown", (event) => {
      if (event.button === 0) {
        event.preventDefault();
        startResizeWindow(direction);
      }
    });
    document.body.append(handle);
  }
}

/** Setzt data-platform am Wurzelelement, damit das CSS plattformgerecht zeichnet. */
function detectPlatform() {
  const agent = navigator.userAgent;
  if (agent.includes("Mac")) {
    return "macos";
  }
  if (agent.includes("Windows")) {
    return "windows";
  }
  return "linux";
}

export function initWindow() {
  const platform = detectPlatform();
  document.documentElement.dataset.platform = platform;
  if (platform === "linux") {
    addResizeHandles();
  }
  document.getElementById("window-minimize").addEventListener("click", minimizeWindow);
  document.getElementById("window-maximize").addEventListener("click", toggleMaximizeWindow);
  document.getElementById("window-close").addEventListener("click", closeWindow);
}
