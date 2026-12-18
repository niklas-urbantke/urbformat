// SPDX-License-Identifier: GPL-3.0-or-later
// Einstiegspunkt der Oberfläche.

import { closeWindow } from "./api.js";
import { initDevices } from "./devices.js";
import { loadIconSprite } from "./icons.js";
import { initImage } from "./image.js";
import { initWindow } from "./window.js";

initWindow();
loadIconSprite();
initDevices();
initImage();
document.getElementById("close-button").addEventListener("click", closeWindow);
