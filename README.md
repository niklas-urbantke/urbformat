# urbformat

Werkzeug zum Erstellen bootfähiger USB-Laufwerke für Windows, macOS und Linux.

urbformat schreibt ISO- und Disk-Images auf USB-Laufwerke, erstellt Installationssticks für Windows und
Linux, formatiert Laufwerke und prüft sie auf Fehler. Funktionsumfang und Aufbau orientieren sich an
[Rufus](https://github.com/pbatard/rufus) von Pete Batard, urbformat bringt sie auf alle drei
Plattformen. Übernommener Code ist in [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md) nachgewiesen.

| Hell | Dunkel |
|---|---|
| ![Hauptfenster von urbformat im hellen Design](docs/screenshots/main-window.png) | ![Hauptfenster von urbformat im dunklen Design](docs/screenshots/main-window-dark.png) |

## Status

In Entwicklung. Unter Linux funktionieren bereits, am echten USB-Stick getestet:

- Schreiben im DD-Modus, auch aus gz, xz, bz2, zstd und ZIP, mit Prüfung nach dem Schreiben
- ISO-Modus für Linux-ISOs: Partitionstabelle MBR oder GPT, FAT32, Dateien kopieren. Der Stick
  startet per UEFI und bei ISOs mit ISOLINUX 6 oder upstream-GRUB (2.12 bis 2.16) auch per BIOS,
  und er bleibt beschreibbar.
- Windows-Installationssticks aus Windows-ISOs: NTFS, ohne install.wim zu teilen, Start
  per BIOS und per UEFI (über UEFI:NTFS, auch mit Secure Boot). Auf Wunsch ohne Hardwareprüfung von
  Windows 11, ohne Microsoft-Konto und mit lokalem Konto.
- Persistenz für Ubuntu, Linux Mint und Debian live: Änderungen im Live-System bleiben erhalten
- FreeDOS-Sticks für BIOS-Updates und Firmware-Werkzeuge, mit Tastaturlayout nach Sprache
- UEFI-Shell-Sticks (Shell 2.2 für x64, ARM64 und 32-Bit-UEFI)
- Grub4DOS-Sticks für BIOS-PCs, auf FAT32 oder NTFS
- Warnung vor UEFI-Bootloadern, die Secure Boot ablehnt (Sperrlisten DBX und SBAT)
- Formatieren ohne Bootfähigkeit mit FAT32, NTFS, exFAT, ext2, ext3 oder ext4
- Prüfung auf defekte Blöcke und gefälschte Kapazität
- Schreiben von VHD und VHDX im DD-Modus
- Sichern eines Laufwerks als Roh-Image, VHD oder VHDX (VHDX ohne leere Bereiche)
- Prüfsummen MD5, SHA-1, SHA-256 und SHA-512
- Kein Start mit Root nötig: Rechte fragt das System über polkit ab
- Oberfläche auf Deutsch und Englisch, nach Systemsprache

Für Windows und macOS ist der Laufwerkszugriff geschrieben, aber noch nicht auf echter Hardware
getestet. Windows-Sticks sind in einer virtuellen Maschine bis zur fertigen Installation getestet,
am echten Stick noch nicht bis zum Start an einem PC.
ISOs mit einem GRUB ihrer Distribution (etwa Ubuntu) starten im ISO-Modus nur per UEFI, im
DD-Modus auch per BIOS. Den genauen Stand beschreibt [docs/STATUS.md](docs/STATUS.md),
den geplanten Funktionsumfang [docs/PLAN.md](docs/PLAN.md).

## Kommandozeile

```bash
urbformat list
```

```bash
urbformat inspect ubuntu.iso
```

```bash
urbformat hash ubuntu.iso -a sha256
```

```bash
urbformat write ubuntu.iso /dev/sdX --verify
```

```bash
urbformat write debian.iso /dev/sdX --mode iso --scheme gpt
```

```bash
urbformat write ubuntu.iso /dev/sdX --persistence 8G
```

```bash
urbformat write Win11.iso /dev/sdX --win-skip-hardware-check --win-local-account Anna
```

```bash
urbformat format /dev/sdX --label Daten --fs ntfs
```

```bash
urbformat format /dev/sdX --freedos --keyboard de
```

```bash
urbformat format /dev/sdX --uefi-shell --scheme gpt
```

```bash
urbformat check /dev/sdX --passes 2
```

```bash
urbformat backup /dev/sdX stick.vhdx
```

Vor dem Überschreiben fragt urbformat nach, Systemlaufwerke verweigert es. Feste Laufwerke und
externe Festplatten sind nur mit `--include-fixed` erlaubt. Statt eines Laufwerks kann auch eine
Datei als Ziel angegeben werden. `write` wählt den Modus selbst: ISOHybrid-Images und Disk-Images
im DD-Modus, andere ISOs im ISO-Modus. Im ISO-Modus kommen Windows-ISOs und ISOs mit Dateien über
4 GB auf NTFS, alle anderen auf FAT32; `--fs` legt das Dateisystem fest.

## Herunterladen

Fertige Programme für Linux (AppImage, deb), Windows (Installer, portable EXE) und macOS (Apple
Silicon und Intel) sowie die Kommandozeile stehen unter
[Releases](https://github.com/niklas-urbantke/urbformat/releases). Die Versionen folgen dem Datum
des Releases, etwa `2026.12.19`. Die Programme sind nicht signiert: Windows zeigt beim ersten Start
eine SmartScreen-Warnung, macOS öffnet die App erst nach Rechtsklick und „Öffnen“.

## Bauen

Benötigt Rust (stable) und Python 3. Unter Linux zusätzlich die Entwicklungspakete von WebKitGTK 4.1,
GTK 3, librsvg und libsoup 3.

```bash
cargo build --release
```

Die Programme liegen danach unter `target/release/`: `urbformat` (Kommandozeile) und
`urbformat-gui` (Oberfläche).

## Entwicklung

Nach dem Klonen die Git-Hooks aktivieren. Sie prüfen vor jedem Commit die Projektregeln aus
[CLAUDE.md](CLAUDE.md):

```bash
git config core.hooksPath .githooks
```

Tests und Prüfungen:

```bash
cargo test --workspace
```

```bash
cargo clippy --workspace --all-targets
```

```bash
python3 scripts/check_rules.py --all
```

Aufbau des Codes: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Entscheidungen:
[docs/DECISIONS.md](docs/DECISIONS.md).

Ein Release entsteht aus einem Tag nach CalVer: Version setzen, Notizen unter
`docs/releases/<Version>.md` schreiben, committen, dann den Tag pushen. Den Rest erledigt der
Workflow `release.yml`.

```bash
python3 scripts/release.py version
```

## Lizenz

GNU General Public License Version 3, siehe [LICENSE](LICENSE). Übernommener Code anderer Projekte
behält die Copyright-Hinweise seiner Autoren, eine Übersicht steht in [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).
