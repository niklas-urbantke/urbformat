// SPDX-License-Identifier: GPL-3.0-or-later
// Eigene Titelleiste: Plattform erkennen und Fensterknöpfe verdrahten.

import { closeWindow, minimizeWindow, toggleMaximizeWindow } from "./api.js";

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
  document.documentElement.dataset.platform = detectPlatform();
  document.getElementById("window-minimize").addEventListener("click", minimizeWindow);
  document.getElementById("window-maximize").addEventListener("click", toggleMaximizeWindow);
  document.getElementById("window-close").addEventListener("click", closeWindow);
}
