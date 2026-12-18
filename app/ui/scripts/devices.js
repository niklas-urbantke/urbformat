// SPDX-License-Identifier: GPL-3.0-or-later
// Laufwerksauswahl.

import { listDevices } from "./api.js";
import { deviceLabel } from "./format.js";
import { setStatus } from "./status.js";

const select = document.getElementById("device-select");
const includeFixed = document.getElementById("include-fixed");
const deviceCount = document.getElementById("device-count");

export async function refreshDevices() {
  try {
    const devices = await listDevices(includeFixed.checked);
    const options = devices.map((device) => new Option(deviceLabel(device), device.path));
    if (options.length === 0) {
      options.push(new Option("Keine Wechseldatenträger gefunden", ""));
    }
    select.replaceChildren(...options);
    deviceCount.textContent = devices.length === 1 ? "1 Laufwerk gefunden" : `${devices.length} Laufwerke gefunden`;
  } catch (error) {
    select.replaceChildren(new Option("Laufwerksliste nicht verfügbar", ""));
    deviceCount.textContent = "";
    setStatus(String(error), true);
  }
}

export function initDevices() {
  document.getElementById("refresh-button").addEventListener("click", refreshDevices);
  includeFixed.addEventListener("change", refreshDevices);
  refreshDevices();
}
