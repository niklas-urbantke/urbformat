// SPDX-License-Identifier: GPL-3.0-or-later
// Übersetzung der Oberfläche: Deutsch für deutschsprachige Systeme, sonst
// Englisch. Texte im HTML tragen ihren Schlüssel in data-i18n (Inhalt),
// data-i18n-title und data-i18n-aria-label; das HTML selbst enthält die
// deutschen Texte, damit es ohne Skript lesbar bleibt.

import de from "../locales/de.js";
import en from "../locales/en.js";

const LOCALES = { de, en };
/** Wer die Sprache selbst festlegen will, setzt diesen Eintrag im localStorage. */
const OVERRIDE_KEY = "urbformat-language";

function pickLanguage() {
  const override = localStorage.getItem(OVERRIDE_KEY);
  if (override in LOCALES) {
    return override;
  }
  const tags = navigator.languages?.length ? navigator.languages : [navigator.language ?? ""];
  for (const tag of tags) {
    const language = tag.slice(0, 2).toLowerCase();
    if (language in LOCALES) {
      return language;
    }
  }
  return "en";
}

export const language = pickLanguage();

/** Text zum Schlüssel, Platzhalter wie {size} aus params. */
export function t(key, params = {}) {
  const text = LOCALES[language][key] ?? de[key] ?? key;
  return text.replace(/\{(\w+)\}/g, (match, name) => (name in params ? String(params[name]) : match));
}

/** Der Umschalter für das helle und dunkle Design kommt aus urbDesign und
    schreibt deutsche Texte; nach jedem Neuzeichnen werden sie ersetzt. */
function translateThemeToggle() {
  const button = document.querySelector("[data-theme-toggle]");
  if (!button) {
    return;
  }
  const apply = () => {
    const dark = document.documentElement.getAttribute("data-theme") === "dark";
    const label = button.querySelector("span");
    if (label) {
      label.textContent = t(dark ? "theme.light" : "theme.dark");
    }
    const title = t(dark ? "theme.toLight" : "theme.toDark");
    button.title = title;
    button.setAttribute("aria-label", title);
  };
  apply();
  new MutationObserver(apply).observe(button, { childList: true });
}

export function translatePage() {
  document.documentElement.lang = language;
  for (const element of document.querySelectorAll("[data-i18n]")) {
    element.textContent = t(element.dataset.i18n);
  }
  for (const element of document.querySelectorAll("[data-i18n-title]")) {
    element.title = t(element.dataset.i18nTitle);
  }
  for (const element of document.querySelectorAll("[data-i18n-aria-label]")) {
    element.setAttribute("aria-label", t(element.dataset.i18nAriaLabel));
  }
  translateThemeToggle();
}
