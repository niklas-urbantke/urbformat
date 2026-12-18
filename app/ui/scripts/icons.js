// SPDX-License-Identifier: GPL-3.0-or-later
// Das Icon-Sprite muss im selben Dokument liegen, sonst greifen die
// Farbvariablen von urbDesign nicht. Deshalb wird es geladen und eingefügt.

export async function loadIconSprite() {
  const response = await fetch("vendor/urbdesign/icons.svg");
  const markup = await response.text();
  const sprite = new DOMParser().parseFromString(markup, "image/svg+xml").documentElement;
  sprite.setAttribute("aria-hidden", "true");
  sprite.setAttribute("hidden", "");
  document.body.prepend(document.importNode(sprite, true));
}
