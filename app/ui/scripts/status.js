// SPDX-License-Identifier: GPL-3.0-or-later
// Statuszeile und Fortschrittsbalken.

const statusText = document.getElementById("status");
const progress = document.getElementById("progress");

export function setStatus(text, isError = false) {
  statusText.textContent = text;
  statusText.classList.toggle("status--error", isError);
}

/** Zeigt an, dass etwas läuft, dessen Dauer unbekannt ist. */
export function setBusy(isBusy) {
  if (isBusy) {
    progress.removeAttribute("value");
  } else {
    progress.value = 0;
  }
}

/** Fortschritt zwischen 0 und 1. */
export function setProgress(fraction) {
  progress.value = Math.min(Math.max(fraction, 0), 1);
}
