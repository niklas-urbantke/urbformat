// SPDX-License-Identifier: GPL-3.0-or-later

import { language, t } from "./i18n.js";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** Größe in Dezimaleinheiten, wie sie auf Laufwerken aufgedruckt ist. */
export function formatSize(bytes) {
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const text = unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${UNITS[unit]}`;
  return language === "de" ? text.replace(".", ",") : text;
}

export function deviceLabel(device) {
  const name = [device.vendor, device.model].filter(Boolean).join(" ") || t("drive.unknown");
  return `${name} (${device.path}), ${formatSize(device.size)}`;
}

/** Macht aus der Image-Erkennung des Kerns lesbare Zeilen. */
export function describeImage(info) {
  const rows = [[t("image.size"), formatSize(info.size)]];
  const kind = info.kind;
  const type = t("image.type");
  if (kind === "Unknown") {
    rows.push([type, t("image.unknown")]);
  } else if (kind.Iso) {
    rows.push([type, "ISO 9660"]);
    rows.push([t("image.label"), kind.Iso.volume_label || "-"]);
    rows.push([t("image.bootable"), kind.Iso.bootable ? t("image.elTorito") : t("image.no")]);
    rows.push([t("image.ddMode"), kind.Iso.hybrid ? t("image.hybrid", { table: kind.Iso.hybrid }) : t("image.needsIso")]);
  } else if (kind.Disk) {
    rows.push([type, t("image.disk", { table: kind.Disk.partition_table })]);
  } else if (kind.Compressed) {
    rows.push([type, t("image.compressed", { format: kind.Compressed })]);
  } else if (kind.VirtualDisk) {
    const disk = kind.VirtualDisk;
    rows.push([type, t("image.virtual", { format: disk.format.toUpperCase() })]);
    rows.push([t("image.diskSize"), formatSize(disk.size)]);
    rows.push([t("image.partitionTable"), disk.partition_table ?? t("image.noTable")]);
  }
  return rows;
}

export function fileName(path) {
  return path.split(/[\\/]/).pop();
}

/** Kurze Zusammenfassung für die Zeile unter der Startart. */
export function summarizeImage(info) {
  const kind = info.kind;
  const size = formatSize(info.size);
  if (kind.Iso) {
    const mode = t(kind.Iso.hybrid ? "summary.hybrid" : "summary.needsIso");
    const bootable = t(kind.Iso.bootable ? "summary.bootable" : "summary.notBootable");
    return t("summary.iso", { bootable, mode, size });
  }
  if (kind.Disk) {
    return t("summary.disk", { table: kind.Disk.partition_table, size });
  }
  if (kind.Compressed) {
    return t("summary.compressed", { format: kind.Compressed, size });
  }
  if (kind.VirtualDisk) {
    const disk = kind.VirtualDisk;
    const params = { format: disk.format.toUpperCase(), table: disk.partition_table, disk: formatSize(disk.size), size };
    return t(disk.partition_table ? "summary.virtual" : "summary.virtualNoTable", params);
  }
  return t("summary.unknown", { size });
}
