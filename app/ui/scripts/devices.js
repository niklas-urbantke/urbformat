// SPDX-License-Identifier: GPL-3.0-or-later
// Laufwerksauswahl.

import { listDevices } from "./api.js";
import { deviceLabel } from "./format.js";
import { t } from "./i18n.js";
import { setStatus } from "./status.js";

const select = document.getElementById("device-select");
const includeFixed = document.getElementById("include-fixed");
const deviceCount = document.getElementById("device-count");

let devicesByPath = new Map();

/** Das ausgewählte Laufwerk oder null. */
export function currentDevice() {
  return devicesByPath.get(select.value) ?? null;
}

export function includeFixedDrives() {
  return includeFixed.checked;
}

function notifySelection() {
  document.dispatchEvent(new Event("selection-change"));
}

export async function refreshDevices() {
  try {
    const devices = await listDevices(includeFixed.checked);
    devicesByPath = new Map(devices.map((device) => [device.path, device]));
    const options = devices.map((device) => new Option(deviceLabel(device), device.path));
    if (options.length === 0) {
      options.push(new Option(t("devices.none"), ""));
    }
    select.replaceChildren(...options);
    deviceCount.textContent = devices.length === 1 ? t("devices.one") : t("devices.many", { count: devices.length });
  } catch (error) {
    devicesByPath = new Map();
    select.replaceChildren(new Option(t("devices.unavailable"), ""));
    deviceCount.textContent = "";
    setStatus(String(error), true);
  }
  notifySelection();
}

export function initDevices() {
  document.getElementById("refresh-button").addEventListener("click", refreshDevices);
  includeFixed.addEventListener("change", refreshDevices);
  select.addEventListener("change", notifySelection);
  refreshDevices();
}
