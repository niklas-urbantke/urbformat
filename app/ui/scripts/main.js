// SPDX-License-Identifier: GPL-3.0-or-later
// Einstiegspunkt der Oberfläche.

import { initDevices } from "./devices.js";
import { translatePage } from "./i18n.js";
import { loadIconSprite } from "./icons.js";
import { initImage } from "./image.js";
import { initOptions } from "./options.js";
import { initWindow } from "./window.js";
import { initWindows } from "./windows.js";
import { initWrite } from "./write.js";

// Zuerst übersetzen, die Module schreiben danach ihre eigenen Texte.
translatePage();
initWindow();
loadIconSprite();
initDevices();
initOptions();
initImage();
initWrite();
initWindows();
