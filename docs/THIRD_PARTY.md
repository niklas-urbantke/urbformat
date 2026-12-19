# Fremder Code und mitgelieferte Komponenten

Jede übernommene Datei und jede mitgelieferte Binärdatei wird hier eingetragen: Herkunft, Version oder
Commit, Lizenz und ob sie verändert wurde. Übernommene Dateien behalten ihre Copyright-Hinweise.
Geänderte Dateien bekommen zusätzlich einen kurzen Hinweis auf die Änderung mit Datum.

## Übernommener Code

| Datei im Projekt | Herkunft | Version/Commit | Lizenz | Geändert |
|---|---|---|---|---|
| `app/ui/vendor/urbdesign/tokens.css`, `components.css`, `icons.svg`, `theme.js` | [urbdesign-basic](https://github.com/niklas-urbantke/urbdesign-basic), eigenes Design-System | `2c9b6d9` (2026-09-14) | eigenes Projekt, keine Lizenzdatei | nein |
| `crates/core/src/syslinux.rs` | SYSLINUX, `libinstaller/syslxmod.c` und `libinstaller/setadv.c`, nach Rust übertragen | 6.04-pre1 | GPL-2.0-or-later | ja, 2026-12-19: nur FAT32, ohne RAID-, Stupid- und Unterverzeichnis-Modus |

## Mitgelieferte Binärdateien

| Datei im Projekt | Herkunft | Version | Lizenz |
|---|---|---|---|
| `crates/core/assets/syslinux/ldlinux.sys`, `ldlinux.bss`, `ldlinux.c32`, `mbr.bin`, `gptmbr.bin` | SYSLINUX von H. Peter Anvin, vorgebaute Dateien aus `syslinux-6.04-pre1.tar.xz` von [kernel.org](https://mirrors.edge.kernel.org/pub/linux/utils/boot/syslinux/Testing/6.04/) (SHA-256 des Archivs `3f6d50a5...fd631d`, stimmt mit `sha256sums.asc` überein) | 6.04-pre1 | GPL-2.0-or-later, Lizenztext in `crates/core/assets/syslinux/COPYING` |

Den Quellcode zu den SYSLINUX-Dateien gibt es im selben Archiv auf kernel.org.
