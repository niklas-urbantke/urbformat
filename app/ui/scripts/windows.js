// SPDX-License-Identifier: GPL-3.0-or-later
// Dialog „Windows-Installation anpassen“: erscheint wie bei Rufus nach dem
// Klick auf Start, wenn ein Windows-Installationsmedium geschrieben wird.

import { userName } from "./api.js";

const layer = document.getElementById("windows-layer");
const hardware = document.getElementById("win-hardware");
const online = document.getElementById("win-online");
const account = document.getElementById("win-account");
const accountName = document.getElementById("win-account-name");
const locale = document.getElementById("win-locale");
const localeName = document.getElementById("win-locale-name");
const privacy = document.getElementById("win-privacy");
const encryption = document.getElementById("win-encryption");
const errorText = document.getElementById("win-error");

/** Zeichen, die Windows in Benutzernamen nicht erlaubt. */
const FORBIDDEN = /["/\\[\]:;|=,+*?<>@]/;
const RESERVED = ["administrator", "guest", "defaultaccount", "system", "administrators", "users"];

/** Übliche Region, wenn das System nur die Sprache meldet. */
const DEFAULT_REGIONS = {
  de: "de-DE", en: "en-US", fr: "fr-FR", es: "es-ES", it: "it-IT", nl: "nl-NL", pl: "pl-PL", pt: "pt-BR",
  cs: "cs-CZ", da: "da-DK", fi: "fi-FI", nb: "nb-NO", sv: "sv-SE", tr: "tr-TR", ru: "ru-RU", uk: "uk-UA",
  ja: "ja-JP", ko: "ko-KR", zh: "zh-CN",
};

/** Sprache mit Region, wie Windows sie erwartet (z. B. de-DE), sonst null. */
function systemLocale() {
  const tags = navigator.languages?.length ? navigator.languages : [navigator.language ?? ""];
  const withRegion = tags.find((tag) => /^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})+$/.test(tag));
  return withRegion ?? DEFAULT_REGIONS[tags[0]?.toLowerCase()] ?? null;
}

function checkName(name) {
  if (!name) {
    return "Bitte einen Namen für das lokale Konto eingeben.";
  }
  if (name.length > 20 || FORBIDDEN.test(name) || name.endsWith(".") || name.trim() !== name) {
    return "Der Name enthält Zeichen, die Windows nicht erlaubt, oder ist länger als 20 Zeichen.";
  }
  if (RESERVED.includes(name.toLowerCase())) {
    return "Dieser Name ist unter Windows reserviert.";
  }
  return null;
}

function collect() {
  return {
    skipHardwareCheck: hardware.checked,
    skipOnlineAccount: online.checked,
    localAccount: account.checked ? accountName.value : null,
    locale: locale.checked ? systemLocale() : null,
    noDataCollection: privacy.checked,
    noDeviceEncryption: encryption.checked,
  };
}

async function prepare() {
  const tag = systemLocale();
  locale.disabled = !tag;
  locale.checked = locale.checked && Boolean(tag);
  localeName.textContent = tag ?? "unbekannt";
  if (!accountName.value) {
    accountName.value = ((await userName().catch(() => null)) ?? "").slice(0, 20);
  }
  accountName.disabled = !account.checked;
  errorText.hidden = true;
}

/** Fragt die Anpassungen ab. Ergebnis: die Optionen oder null bei Abbruch. */
export async function askWindowsOptions() {
  await prepare();
  layer.hidden = false;
  document.getElementById("win-ok").focus();
  return new Promise((resolve) => {
    const finish = (answer) => {
      layer.hidden = true;
      resolve(answer);
    };
    document.getElementById("win-ok").onclick = () => {
      const problem = account.checked ? checkName(accountName.value) : null;
      if (problem) {
        errorText.textContent = problem;
        errorText.hidden = false;
        accountName.focus();
        return;
      }
      finish(collect());
    };
    document.getElementById("win-cancel").onclick = () => finish(null);
  });
}

export function initWindows() {
  account.addEventListener("change", () => {
    accountName.disabled = !account.checked;
    if (account.checked) {
      accountName.focus();
    }
  });
}
