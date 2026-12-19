// SPDX-License-Identifier: GPL-3.0-or-later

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
  return text.replace(".", ",");
}

export function deviceLabel(device) {
  const name = [device.vendor, device.model].filter(Boolean).join(" ") || "Unbekanntes Laufwerk";
  return `${name} (${device.path}), ${formatSize(device.size)}`;
}

/** Macht aus der Image-Erkennung des Kerns lesbare Zeilen. */
export function describeImage(info) {
  const rows = [["Größe", formatSize(info.size)]];
  const kind = info.kind;
  if (kind === "Unknown") {
    rows.push(["Typ", "Unbekannt"]);
  } else if (kind.Iso) {
    rows.push(["Typ", "ISO 9660"]);
    rows.push(["Bezeichnung", kind.Iso.volume_label || "-"]);
    rows.push(["Bootfähig", kind.Iso.bootable ? "Ja (El Torito)" : "Nein"]);
    rows.push(["DD-Modus", kind.Iso.hybrid ? `Ja (ISOHybrid, ${kind.Iso.hybrid})` : "Nein, braucht den ISO-Modus"]);
  } else if (kind.Disk) {
    rows.push(["Typ", `Disk-Image (${kind.Disk.partition_table})`]);
  } else if (kind.Compressed) {
    rows.push(["Typ", `Komprimiertes Image (${kind.Compressed})`]);
  } else if (kind.VirtualDisk) {
    const disk = kind.VirtualDisk;
    rows.push(["Typ", `Virtuelle Festplatte (${disk.format.toUpperCase()})`]);
    rows.push(["Größe der Platte", formatSize(disk.size)]);
    rows.push(["Partitionstabelle", disk.partition_table ?? "keine"]);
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
    const mode = kind.Iso.hybrid ? "ISOHybrid, DD-Modus möglich" : "braucht den ISO-Modus";
    return `ISO 9660, ${kind.Iso.bootable ? "bootfähig" : "nicht bootfähig"}, ${mode}, ${size}`;
  }
  if (kind.Disk) {
    return `Disk-Image mit ${kind.Disk.partition_table}-Partitionstabelle, ${size}`;
  }
  if (kind.Compressed) {
    return `Komprimiertes Image (${kind.Compressed}), ${size}`;
  }
  if (kind.VirtualDisk) {
    const disk = kind.VirtualDisk;
    const table = disk.partition_table ? `mit ${disk.partition_table}-Partitionstabelle` : "ohne Partitionstabelle";
    return `${disk.format.toUpperCase()} ${table}, Platte ${formatSize(disk.size)}, Datei ${size}`;
  }
  return `Unbekanntes Format, ${size}`;
}
