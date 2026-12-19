// SPDX-License-Identifier: GPL-3.0-or-later
// Einstiegspunkt der Oberfläche.

import { initDevices } from "./devices.js";
import { loadIconSprite } from "./icons.js";
import { initImage } from "./image.js";
import { initWindow } from "./window.js";
import { initWrite } from "./write.js";

initWindow();
loadIconSprite();
initDevices();
initImage();
initWrite();
