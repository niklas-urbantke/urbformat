// SPDX-License-Identifier: GPL-3.0-or-later
// Image-Auswahl, Erkennung und Prüfsummen.

import { chooseImage, hashImage, initialImage, inspectImage, isoBootSupport } from "./api.js";
import { describeImage, fileName, summarizeImage } from "./format.js";
import { setBusy, setStatus } from "./status.js";

const bootSelect = document.getElementById("boot-select");
const imageOption = bootSelect.querySelector('option[value="image"]');
const summary = document.getElementById("image-summary");
const labelInput = document.getElementById("label-input");
const hashButton = document.getElementById("hash-button");
const hashPanel = document.getElementById("hash-panel");
const hashResults = document.getElementById("hash-results");

let imagePath = null;
let imageInfo = null;
let bootSupport = null;

/**
 * Das gewählte Image als { path, info, boot } oder null. boot beschreibt bei
 * ISOs den Start im ISO-Modus ({ uefi, biosUnsupported }), sonst null.
 */
export function currentImage() {
  return imagePath ? { path: imagePath, info: imageInfo, boot: bootSupport } : null;
}

function fillDetails(list, rows) {
  list.replaceChildren(
    ...rows.flatMap(([term, value]) => {
      const dt = document.createElement("dt");
      dt.textContent = term;
      const dd = document.createElement("dd");
      dd.textContent = value;
      return [dt, dd];
    }),
  );
}

async function selectImage() {
  const path = await chooseImage();
  if (path) {
    await loadImage(path);
  }
}

async function loadImage(path) {
  hashPanel.hidden = true;
  try {
    const info = await inspectImage(path);
    // Fehler beim Blick in den Verzeichnisbaum sind kein Grund, das Image abzulehnen.
    const boot = info.kind.Iso ? await isoBootSupport(path).catch(() => null) : null;
    imagePath = path;
    imageInfo = info;
    bootSupport = boot;
    imageOption.textContent = fileName(path);
    // Eine neue Auswahl bedeutet immer: dieses Image schreiben.
    bootSelect.value = "image";
    summary.textContent = summarizeImage(info);
    summary.title = describeImage(info).map(([term, value]) => `${term}: ${value}`).join("\n");
    summary.hidden = false;
    // Wie Rufus: die Bezeichnung des Images als Vorschlag übernehmen.
    // Vorschlag im Rahmen dessen, was FAT erlaubt: höchstens 11 Großbuchstaben.
    labelInput.value = info.kind.Iso ? info.kind.Iso.volume_label.toUpperCase().slice(0, 11).trim() : "";
    hashButton.disabled = false;
    setStatus("Bereit");
  } catch (error) {
    setStatus(String(error), true);
  }
  document.dispatchEvent(new Event("image-change"));
}

async function computeHashes() {
  if (!imagePath) {
    return;
  }
  hashButton.disabled = true;
  setBusy(true);
  setStatus("Prüfsummen werden berechnet");
  try {
    const results = await hashImage(imagePath);
    fillDetails(hashResults, results.map((result) => [result.algorithm, result.hex]));
    hashPanel.hidden = false;
    setStatus("Prüfsummen berechnet");
  } catch (error) {
    setStatus(String(error), true);
  } finally {
    setBusy(false);
    hashButton.disabled = false;
  }
}

export async function initImage() {
  document.getElementById("select-button").addEventListener("click", selectImage);
  hashButton.addEventListener("click", computeHashes);
  const path = await initialImage();
  if (path) {
    await loadImage(path);
  }
}
