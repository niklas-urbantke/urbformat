// SPDX-License-Identifier: GPL-3.0-or-later
// Start, Bestätigung, Fortschritt und Abbruch eines Schreibvorgangs.

import { cancelWrite, chooseBackupFile, closeWindow, onWriteFinished, onWriteProgress, startWrite } from "./api.js";
import { currentDevice, includeFixedDrives, refreshDevices } from "./devices.js";
import { deviceLabel, formatSize } from "./format.js";
import { currentImage } from "./image.js";
import { currentOptions } from "./options.js";
import { t } from "./i18n.js";
import { setBusy, setProgress, setStatus } from "./status.js";
import { askWindowsOptions } from "./windows.js";

const startButton = document.getElementById("start-button");
const closeButton = document.getElementById("close-button");
const controls = document.getElementById("controls");
const verifyCheck = document.getElementById("verify-check");
const confirmLayer = document.getElementById("confirm-layer");
const confirmText = document.getElementById("confirm-text");
const backupButton = document.getElementById("backup-button");

/** Name einer Phase des Kerns, unbekannte bleiben, wie sie sind. */
function phaseLabel(phase) {
  const key = `phase.${phase}`;
  const label = t(key);
  return label === key ? phase : label;
}

let running = false;
/** "write" oder "backup", bestimmt die Meldungen am Ende. */
let kind = "write";
let speed = { phase: null, time: 0, done: 0, bytesPerSecond: 0 };

function updateStartButton() {
  // currentOptions ist ohne passendes Image null, nur das Formatieren braucht keins.
  startButton.disabled = running || !currentDevice() || !currentOptions();
  backupButton.disabled = running || !currentDevice();
}

function setRunning(isRunning) {
  running = isRunning;
  controls.disabled = isRunning;
  closeButton.textContent = t(isRunning ? "action.cancel" : "action.close");
  updateStartButton();
}

function askForConfirmation(device) {
  confirmText.textContent = t("confirm.text", { device: deviceLabel(device) });
  confirmLayer.hidden = false;
  document.getElementById("confirm-cancel").focus();
  return new Promise((resolve) => {
    const finish = (answer) => {
      confirmLayer.hidden = true;
      resolve(answer);
    };
    document.getElementById("confirm-ok").onclick = () => finish(true);
    document.getElementById("confirm-cancel").onclick = () => finish(false);
  });
}

async function start() {
  const device = currentDevice();
  const image = currentImage();
  const options = currentOptions();
  if (!device || !options) {
    return;
  }
  // Wie Rufus: bei Windows-Medien erst die Anpassungen, dann die Warnung vor dem Löschen.
  if (options.mode === "iso" && image?.boot?.windows) {
    const windows = await askWindowsOptions();
    if (!windows) {
      return;
    }
    options.windows = windows;
  }
  if (!(await askForConfirmation(device))) {
    return;
  }
  await run("write", {
    devicePath: device.path,
    imagePath: image?.path ?? null,
    verify: verifyCheck.checked,
    includeFixed: includeFixedDrives(),
    ...options,
  });
}

/** Startet einen Vorgang im Hintergrund, Fortschritt und Ende kommen als Ereignisse. */
async function run(jobKind, request) {
  kind = jobKind;
  setRunning(true);
  speed = { phase: null, time: 0, done: 0, bytesPerSecond: 0 };
  setBusy(true);
  setStatus(phaseLabel("preparing"));
  try {
    await startWrite(request);
  } catch (error) {
    setRunning(false);
    setBusy(false);
    setStatus(String(error), true);
  }
}

/** Wie Rufus: das ganze Laufwerk als Image sichern, Vorgabe VHDX. Liest nur, keine Rückfrage. */
async function backup() {
  const device = currentDevice();
  if (!device || running) {
    return;
  }
  const name = (device.model || t("drive.fallbackName")).trim().replace(/[^\w.-]+/g, "_");
  const path = await chooseBackupFile(`${name}.vhdx`);
  if (!path) {
    return;
  }
  await run("backup", {
    devicePath: device.path,
    imagePath: path,
    verify: false,
    includeFixed: includeFixedDrives(),
    mode: "backup",
    scheme: "mbr",
    label: null,
  });
}

/** Geschwindigkeit als gleitender Mittelwert, damit die Anzeige nicht springt. */
function updateSpeed(progress) {
  const now = performance.now();
  if (speed.phase !== progress.phase) {
    speed = { phase: progress.phase, time: now, done: progress.done, bytesPerSecond: 0 };
    return;
  }
  const seconds = (now - speed.time) / 1000;
  if (seconds >= 0.5) {
    const current = (progress.done - speed.done) / seconds;
    speed.bytesPerSecond = speed.bytesPerSecond ? speed.bytesPerSecond * 0.7 + current * 0.3 : current;
    speed.time = now;
    speed.done = progress.done;
  }
}

function showProgress(progress) {
  const label = phaseLabel(progress.phase);
  if (progress.total === null || progress.total === undefined) {
    setBusy(true);
    setStatus(label);
    return;
  }
  updateSpeed(progress);
  const fraction = progress.total ? progress.done / progress.total : 1;
  setProgress(fraction);
  const percent = Math.floor(fraction * 100);
  const rate = speed.bytesPerSecond ? `, ${formatSize(speed.bytesPerSecond)}/s` : "";
  setStatus(t("phase.progress", { phase: label, percent, rate }));
}

/** Häufige Fehler des Kerns verständlich erklärt, die übrigen bleiben englisch. */
function explainError(message) {
  if (message.includes("may be faulty, a bad block check tells")) {
    return t("error.faulty");
  }
  return message;
}

function showFinished(result) {
  setRunning(false);
  if (result.ok) {
    setProgress(1);
    const warning = result.warning ? ` ${result.warning}` : "";
    // Beim reinen Formatieren gibt es keine Datenmenge, die sich zu nennen lohnt.
    const size = formatSize(result.written);
    const what =
      kind === "backup" ? t("done.saved", { size }) : result.written > 0 ? t("done.written", { size }) : t("done.formatted");
    setStatus(`${t("done.message", { what })}${warning}`, Boolean(result.warning));
  } else if (result.cancelled) {
    setBusy(false);
    setStatus(t(kind === "backup" ? "cancelled.backup" : "cancelled.write"), true);
  } else {
    setBusy(false);
    setStatus(explainError(result.message), true);
  }
  refreshDevices();
}

export function initWrite() {
  startButton.addEventListener("click", start);
  backupButton.addEventListener("click", backup);
  closeButton.addEventListener("click", () => (running ? cancelWrite() : closeWindow()));
  document.addEventListener("selection-change", updateStartButton);
  onWriteProgress(showProgress);
  onWriteFinished(showFinished);
}
