// SPDX-License-Identifier: GPL-3.0-or-later
// Schreibmodus und Formatierungsoptionen, abhängig vom gewählten Image.

import { currentImage } from "./image.js";

const bootSelect = document.getElementById("boot-select");
const modeSelect = document.getElementById("mode-select");
const partitionSelect = document.getElementById("partition-select");
const targetSelect = document.getElementById("target-select");
const labelInput = document.getElementById("label-input");
const filesystemSelect = document.getElementById("filesystem-select");
const modeHint = document.getElementById("mode-hint");
const badBlocksCheck = document.getElementById("badblocks-check");
const badBlocksPasses = document.getElementById("badblocks-passes");

const HINTS = {
  none: "Bitte zuerst ein Image auswählen.",
  dd: "Im DD-Modus wird das Image unverändert geschrieben, Formatierungsoptionen entfallen.",
  iso: "Die Dateien des ISOs werden kopiert, der Stick bleibt beschreibbar.",
  unsupported: "Dieses Image lässt sich weder im ISO- noch im DD-Modus sinnvoll schreiben.",
  format: "Das Laufwerk bekommt eine leere FAT32-Partition und ist nicht bootfähig.",
  freedos:
    "FreeDOS startet nur per BIOS, bei neueren PCs nur mit eingeschaltetem CSM. Das Tastaturlayout folgt der Systemsprache.",
};

/** Formatieren statt ein Image zu schreiben: Startart „Nicht bootfähig“ oder FreeDOS. */
function formatOnly() {
  return bootSelect.value === "none" || bootSelect.value === "freedos";
}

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

/** Zielsystem im ISO-Modus: BIOS kommt dazu, wenn das ISO per ISOLINUX 6 startet. */
function isoTarget(image) {
  return image.boot && !image.boot.biosUnsupported ? "bios-uefi" : "uefi";
}

/** Die Gründe kommen aus dem Kern auf Englisch, die häufigen gibt es übersetzt. */
function biosReason(reason) {
  if (reason.startsWith("the ISO does not boot via ISOLINUX")) {
    return "Das ISO startet nicht über ISOLINUX";
  }
  if (reason.startsWith("the ISO uses ISOLINUX")) {
    return "Das ISO nutzt eine andere ISOLINUX-Version als urbformat";
  }
  return reason;
}

function applyMode() {
  if (formatOnly()) {
    const freedos = bootSelect.value === "freedos";
    modeSelect.disabled = true;
    modeSelect.value = freedos ? "freedos" : "format";
    // DOS kennt keine GPT.
    if (freedos) {
      partitionSelect.value = "mbr";
    }
    partitionSelect.disabled = freedos;
    labelInput.disabled = false;
    filesystemSelect.disabled = false;
    targetSelect.value = freedos ? "bios" : "none";
    modeHint.textContent = freedos ? HINTS.freedos : HINTS.format;
    document.dispatchEvent(new Event("selection-change"));
    return;
  }
  const image = currentImage();
  const modes = image ? modesFor(image.info) : [];
  const mode = modes.includes(modeSelect.value) ? modeSelect.value : null;
  const isoMode = mode === "iso";
  partitionSelect.disabled = !isoMode;
  labelInput.disabled = !isoMode;
  filesystemSelect.disabled = !isoMode;
  targetSelect.value = isoMode ? isoTarget(image) : "image";
  modeHint.textContent = !image ? HINTS.none : HINTS[mode ?? "unsupported"];
  if (isoMode && image.boot?.biosUnsupported) {
    modeHint.textContent += ` Kein BIOS-Start: ${biosReason(image.boot.biosUnsupported)}.`;
  }
  const revoked = image?.boot?.revokedLoaders ?? [];
  if (revoked.length > 0) {
    // Gilt für DD- und ISO-Modus, die Bootloader sind dieselben.
    const names = revoked.map((loader) => loader.path).join(", ");
    modeHint.textContent += ` Achtung: ${names} ist für Secure Boot gesperrt, der Stick startet nur mit ausgeschaltetem Secure Boot.`;
  }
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

function onBootChange() {
  if (formatOnly()) {
    labelInput.value = bootSelect.value === "freedos" ? "FREEDOS" : labelInput.value || "USB";
    applyMode();
  } else {
    onImageChange();
  }
}

/** Durchgänge der Blockprüfung vor dem Schreiben, 0 ohne Prüfung. */
function badBlockPasses() {
  return badBlocksCheck.checked ? Number(badBlocksPasses.value) : 0;
}

/** Die Optionen für den Schreibvorgang oder null, wenn nichts Sinnvolles möglich ist. */
export function currentOptions() {
  if (formatOnly()) {
    return {
      mode: bootSelect.value === "freedos" ? "freedos" : "format",
      scheme: partitionSelect.value,
      label: labelInput.value.trim() || null,
      badBlockPasses: badBlockPasses(),
      language: navigator.language,
    };
  }
  const image = currentImage();
  if (!image || !modesFor(image.info).includes(modeSelect.value)) {
    return null;
  }
  return {
    mode: modeSelect.value,
    scheme: partitionSelect.value,
    label: labelInput.value.trim() || null,
    badBlockPasses: badBlockPasses(),
  };
}

export function initOptions() {
  modeSelect.addEventListener("change", applyMode);
  bootSelect.addEventListener("change", onBootChange);
  badBlocksCheck.addEventListener("change", () => {
    badBlocksPasses.disabled = !badBlocksCheck.checked;
  });
  labelInput.addEventListener("input", () => {
    // FAT kennt nur Großbuchstaben in der Bezeichnung.
    labelInput.value = labelInput.value.toUpperCase();
  });
  document.addEventListener("image-change", onImageChange);
  applyMode();
}
