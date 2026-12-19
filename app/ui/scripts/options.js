// SPDX-License-Identifier: GPL-3.0-or-later
// Schreibmodus und Formatierungsoptionen, abhängig vom gewählten Image.

import { currentImage } from "./image.js";

const modeSelect = document.getElementById("mode-select");
const partitionSelect = document.getElementById("partition-select");
const targetSelect = document.getElementById("target-select");
const labelInput = document.getElementById("label-input");
const filesystemSelect = document.getElementById("filesystem-select");
const modeHint = document.getElementById("mode-hint");

const HINTS = {
  none: "Bitte zuerst ein Image auswählen.",
  dd: "Im DD-Modus wird das Image unverändert geschrieben, Formatierungsoptionen entfallen.",
  iso: "Der Stick startet per UEFI. Der BIOS-Start im ISO-Modus folgt in einer späteren Version.",
  unsupported: "Dieses Image lässt sich weder im ISO- noch im DD-Modus sinnvoll schreiben.",
};

/** Welche Modi zum Image passen, der erste ist die Vorgabe. */
function modesFor(info) {
  const kind = info.kind;
  if (kind.Iso) {
    // Hybride ISOs starten im DD-Modus auch per BIOS, das kann der ISO-Modus noch nicht.
    return kind.Iso.hybrid ? ["dd", "iso"] : ["iso"];
  }
  if (kind.Disk || kind.Compressed) {
    return ["dd"];
  }
  return [];
}

function applyMode() {
  const image = currentImage();
  const modes = image ? modesFor(image.info) : [];
  const mode = modes.includes(modeSelect.value) ? modeSelect.value : null;
  const isoMode = mode === "iso";
  partitionSelect.disabled = !isoMode;
  labelInput.disabled = !isoMode;
  filesystemSelect.disabled = !isoMode;
  targetSelect.value = isoMode ? "uefi" : "image";
  modeHint.textContent = !image ? HINTS.none : HINTS[mode ?? "unsupported"];
  document.dispatchEvent(new Event("selection-change"));
}

function onImageChange() {
  const image = currentImage();
  const modes = image ? modesFor(image.info) : [];
  for (const option of modeSelect.options) {
    option.disabled = !modes.includes(option.value);
  }
  modeSelect.disabled = modes.length < 2;
  if (modes.length > 0) {
    modeSelect.value = modes[0];
  }
  applyMode();
}

/** Die Optionen für den Schreibvorgang oder null, wenn nichts Sinnvolles möglich ist. */
export function currentOptions() {
  const image = currentImage();
  if (!image || !modesFor(image.info).includes(modeSelect.value)) {
    return null;
  }
  return {
    mode: modeSelect.value,
    scheme: partitionSelect.value,
    label: labelInput.value.trim() || null,
  };
}

export function initOptions() {
  modeSelect.addEventListener("change", applyMode);
  labelInput.addEventListener("input", () => {
    // FAT kennt nur Großbuchstaben in der Bezeichnung.
    labelInput.value = labelInput.value.toUpperCase();
  });
  document.addEventListener("image-change", onImageChange);
  applyMode();
}
