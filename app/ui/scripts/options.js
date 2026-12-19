// SPDX-License-Identifier: GPL-3.0-or-later
// Schreibmodus und Formatierungsoptionen, abhängig vom gewählten Image.

import { language, t } from "./i18n.js";
import { currentImage } from "./image.js";

const bootSelect = document.getElementById("boot-select");
const modeSelect = document.getElementById("mode-select");
const partitionSelect = document.getElementById("partition-select");
const targetSelect = document.getElementById("target-select");
const labelInput = document.getElementById("label-input");
const filesystemSelect = document.getElementById("filesystem-select");
const modeHint = document.getElementById("mode-hint");
const badBlocksCheck = document.getElementById("badblocks-check");
const badBlocksPasses = document.getElementById("badblocks-passes");
const persistenceField = document.getElementById("persistence-field");
const persistenceInput = document.getElementById("persistence-input");
const GIB = 1024 ** 3;

/** Hinweis unter den Formatierungsoptionen, Schlüssel ohne das Präfix „hint.“. */
function hint(name) {
  return t(`hint.${name}`);
}

/** Startarten, die nur formatieren und Dateien mitbringen statt ein Image zu schreiben. */
const BUNDLED = {
  freedos: { label: "FREEDOS", target: "bios", fileSystems: ["fat32"], mbrOnly: true },
  uefishell: { label: "UEFI_SHELL", target: "uefi", fileSystems: ["fat32"], mbrOnly: false },
  grub4dos: { label: "GRUB4DOS", target: "bios", fileSystems: ["fat32", "ntfs"], mbrOnly: true },
};

/** Formatieren statt ein Image zu schreiben: Startart „Nicht bootfähig“ oder eine aus BUNDLED. */
function formatOnly() {
  return bootSelect.value === "none" || bootSelect.value in BUNDLED;
}

/** Welche Modi zum Image passen, der erste ist die Vorgabe. */
function modesFor(info) {
  const kind = info.kind;
  if (kind.Iso) {
    // Hybride ISOs starten im DD-Modus auch per BIOS, das kann der ISO-Modus noch nicht.
    return kind.Iso.hybrid ? ["dd", "iso"] : ["iso"];
  }
  if (kind.Disk || kind.Compressed || kind.VirtualDisk) {
    return ["dd"];
  }
  return [];
}

/** Zielsystem im ISO-Modus: BIOS kommt dazu, wenn der Kern einen BIOS-Start plant. */
function isoTarget(image) {
  return image.boot && !biosSupport(image, filesystemSelect.value) ? "bios-uefi" : "uefi";
}

/** Bezeichnungen: FAT erlaubt 11 Großbuchstaben, exFAT 11, NTFS 32 und ext 16 beliebige Zeichen. */
const LABEL_LIMITS = { fat32: 11, exfat: 11, ntfs: 32, ext2: 16, ext3: 16, ext4: 16 };
/** ext gibt es nur beim leeren Formatieren. */
const EXT_FILE_SYSTEMS = ["ext2", "ext3", "ext4"];

function setExtAllowed(allowed) {
  for (const value of EXT_FILE_SYSTEMS) {
    filesystemSelect.querySelector(`option[value="${value}"]`).disabled = !allowed;
  }
}

function applyLabelLimit() {
  const fileSystem = filesystemSelect.value;
  labelInput.maxLength = LABEL_LIMITS[fileSystem] ?? LABEL_LIMITS.fat32;
  labelInput.value = labelInput.value.slice(0, labelInput.maxLength);
  if (fileSystem === "fat32") {
    labelInput.value = labelInput.value.toUpperCase();
  }
}

/** Wie Rufus: die Bezeichnung des Images als Vorschlag übernehmen. */
function suggestLabel(image) {
  labelInput.value = image?.info.kind.Iso ? image.info.kind.Iso.volume_label.trim() : "";
  applyLabelLimit();
}

/** Dateisystem im ISO-Modus: wie vom Kern empfohlen, FAT32 nur, wenn alle Dateien passen. */
function applyFileSystem(image, isoMode) {
  const ntfs = filesystemSelect.querySelector('option[value="ntfs"]');
  const exfat = filesystemSelect.querySelector('option[value="exfat"]');
  const fat32 = filesystemSelect.querySelector('option[value="fat32"]');
  ntfs.disabled = !isoMode;
  exfat.disabled = !isoMode;
  fat32.disabled = Boolean(isoMode && image?.boot?.requiresNtfs);
  setExtAllowed(false);
  if (!isoMode) {
    filesystemSelect.value = "fat32";
  } else if (image?.boot) {
    filesystemSelect.value = image.boot.fileSystem;
  }
}

/** Die Gründe kommen aus dem Kern auf Englisch; für andere Sprachen gibt es die häufigen übersetzt. */
const BIOS_REASONS = [
  ["SYSLINUX needs FAT32", "bios.syslinuxFat32"],
  ["there is no BIOS boot code for exFAT", "bios.exfat"],
  ["the Windows ISO has no BOOTMGR", "bios.noBootmgr"],
  ["the ISO does not boot via ISOLINUX", "bios.noIsolinux"],
  ["the ISO uses ISOLINUX", "bios.isolinuxVersion"],
  ["the ISO uses the distribution build", "bios.grubDistribution"],
  ["the ISO uses GRUB", "bios.grubVersion"],
  ["GRUB needs the MBR partition scheme", "bios.grubMbr"],
];

function biosReason(reason) {
  if (language === "en") {
    return reason;
  }
  const known = BIOS_REASONS.find(([prefix]) => reason.startsWith(prefix));
  return known ? t(known[1]) : reason;
}

function applyMode() {
  if (formatOnly()) {
    const bundled = BUNDLED[bootSelect.value];
    persistenceField.hidden = true;
    modeSelect.disabled = true;
    modeSelect.value = bundled ? bootSelect.value : "format";
    // DOS kennt keine GPT, der Lader von Grub4DOS liegt, wo GPT seine Tabelle hat.
    if (bundled?.mbrOnly) {
      partitionSelect.value = "mbr";
    }
    partitionSelect.disabled = Boolean(bundled?.mbrOnly);
    labelInput.disabled = false;
    // Leer formatieren geht mit allem außer UDF, die Startarten bringen ihre eigene Auswahl mit.
    for (const option of filesystemSelect.options) {
      if (option.value !== "udf") {
        option.disabled = Boolean(bundled) && !bundled.fileSystems.includes(option.value);
      }
    }
    if (bundled && !bundled.fileSystems.includes(filesystemSelect.value)) {
      filesystemSelect.value = bundled.fileSystems[0];
    }
    filesystemSelect.disabled = Boolean(bundled) && bundled.fileSystems.length < 2;
    applyLabelLimit();
    targetSelect.value = bundled ? bundled.target : "none";
    const formatHints = {
      fat32: "format",
      ntfs: "formatNtfs",
      exfat: "formatExfat",
      ext2: "formatExt",
      ext3: "formatExt",
      ext4: "formatExt",
    };
    modeHint.textContent = hint(bundled ? bootSelect.value : formatHints[filesystemSelect.value]);
    document.dispatchEvent(new Event("selection-change"));
    return;
  }
  const image = currentImage();
  const modes = image ? modesFor(image.info) : [];
  const mode = modes.includes(modeSelect.value) ? modeSelect.value : null;
  const isoMode = mode === "iso";
  partitionSelect.disabled = !isoMode;
  labelInput.disabled = !isoMode;
  filesystemSelect.disabled = !isoMode;
  targetSelect.value = isoMode ? isoTarget(image) : "image";
  modeHint.textContent = hint(!image ? "none" : (mode ?? "unsupported"));
  if (isoMode && filesystemSelect.value === "ntfs") {
    modeHint.textContent = image.boot?.windows ? hint("windows") : `${hint("iso")} ${hint("ntfs")}`;
  }
  if (isoMode && filesystemSelect.value === "exfat") {
    modeHint.textContent = `${hint("iso")} ${hint("exfat")}`;
  }
  // Persistenz wie bei Rufus nur für Ubuntu- und Debian-Live-ISOs auf FAT32.
  const persistence = isoMode && Boolean(image.boot?.persistence) && filesystemSelect.value === "fat32";
  persistenceField.hidden = !persistence;
  if (persistence && persistenceSize() > 0) {
    modeHint.textContent += ` ${hint("persistence")}`;
  }
  const biosProblem = isoMode && image.boot ? biosSupport(image, filesystemSelect.value) : null;
  if (biosProblem) {
    modeHint.textContent += ` ${t("hint.noBios", { reason: biosReason(biosProblem) })}`;
  }
  const revoked = image?.boot?.revokedLoaders ?? [];
  if (revoked.length > 0) {
    // Gilt für DD- und ISO-Modus, die Bootloader sind dieselben.
    const names = revoked.map((loader) => loader.path).join(", ");
    modeHint.textContent += ` ${t("hint.revoked", { names })}`;
  }
  document.dispatchEvent(new Event("selection-change"));
}

function onImageChange() {
  const image = currentImage();
  const modes = image ? modesFor(image.info) : [];
  for (const option of modeSelect.options) {
    option.disabled = !modes.includes(option.value);
  }
  modeSelect.disabled = modes.length < 2;
  if (modes.length > 0) {
    modeSelect.value = modes[0];
  }
  applyFileSystem(image, modes.includes("iso") && modeSelect.value === "iso");
  suggestLabel(image);
  applyMode();
}

/** Ein anderes Dateisystem ändert den BIOS-Start und die erlaubte Bezeichnung. */
function onFileSystemChange() {
  if (formatOnly()) {
    applyMode();
    return;
  }
  // Den BIOS-Start fürs neue Dateisystem liest applyMode über biosSupport.
  suggestLabel(currentImage());
  applyMode();
}

/** Warum kein BIOS-Start möglich ist, null wenn doch: so wie der Kern ihn
    für dieses Dateisystem plant, GRUB zusätzlich nur mit MBR. */
function biosSupport(image, fileSystem) {
  const boot = image.boot;
  const option = (boot.biosByFileSystem ?? []).find((entry) => entry.fileSystem === fileSystem);
  if (!option) {
    return fileSystem === boot.fileSystem ? boot.biosUnsupported : "the ISO does not boot via ISOLINUX";
  }
  if (option.needsMbr && partitionSelect.value === "gpt") {
    return "GRUB needs the MBR partition scheme for BIOS boot";
  }
  return option.unsupported;
}

function onBootChange() {
  if (formatOnly()) {
    labelInput.value = BUNDLED[bootSelect.value]?.label ?? (labelInput.value || "USB");
    // Das Dateisystem eines zuvor gewählten ISOs gilt nicht fürs Formatieren.
    filesystemSelect.value = "fat32";
    applyMode();
  } else {
    onImageChange();
  }
}

/** Größe der persistenten Partition in Bytes, 0 ohne. */
function persistenceSize() {
  return persistenceField.hidden ? 0 : Math.max(0, Math.floor(Number(persistenceInput.value) || 0)) * GIB;
}

/** Durchgänge der Blockprüfung vor dem Schreiben, 0 ohne Prüfung. */
function badBlockPasses() {
  return badBlocksCheck.checked ? Number(badBlocksPasses.value) : 0;
}

/** Die Optionen für den Schreibvorgang oder null, wenn nichts Sinnvolles möglich ist. */
export function currentOptions() {
  if (formatOnly()) {
    return {
      mode: bootSelect.value in BUNDLED ? bootSelect.value : "format",
      scheme: partitionSelect.value,
      label: labelInput.value.trim() || null,
      fileSystem: filesystemSelect.value,
      badBlockPasses: badBlockPasses(),
      language: navigator.language,
    };
  }
  const image = currentImage();
  if (!image || !modesFor(image.info).includes(modeSelect.value)) {
    return null;
  }
  return {
    mode: modeSelect.value,
    scheme: partitionSelect.value,
    label: labelInput.value.trim() || null,
    fileSystem: modeSelect.value === "iso" ? filesystemSelect.value : null,
    persistence: persistenceSize() || null,
    badBlockPasses: badBlockPasses(),
  };
}

export function initOptions() {
  modeSelect.addEventListener("change", applyMode);
  bootSelect.addEventListener("change", onBootChange);
  badBlocksCheck.addEventListener("change", () => {
    badBlocksPasses.disabled = !badBlocksCheck.checked;
  });
  // FAT kennt nur Großbuchstaben in der Bezeichnung.
  labelInput.addEventListener("input", applyLabelLimit);
  filesystemSelect.addEventListener("change", onFileSystemChange);
  // GRUB startet per BIOS nur mit MBR, das Zielsystem folgt dem Schema.
  partitionSelect.addEventListener("change", applyMode);
  persistenceInput.addEventListener("input", applyMode);
  document.addEventListener("image-change", onImageChange);
  applyMode();
}
