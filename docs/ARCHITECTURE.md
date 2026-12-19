# Architektur

Tech-Stack: Rust und Tauri 2 (D-010). Die Tabelle „Module“ beschreibt das Zielbild, die Ordnerstruktur
den heutigen Stand.

## Ordnerstruktur

```
crates/core/        urbformat-core: plattformunabhängiger Kern, kennt nur Datenströme
  src/hash.rs         Prüfsummen in einem Durchlauf
  src/image.rs        Image-Erkennung anhand der ersten Bytes
  src/source.rs       Image als Datenstrom, Entpacken, Fortschritt
  src/zip.rs          ZIP-Archiv mit einer Datei lesen (für den DD-Modus)
  src/virtual_disk/   VHD und VHDX lesen (fest und dynamisch), festes VHD und dynamisches VHDX
                      schreiben; src/crc32c.rs für die Prüfsummen von VHDX
  src/write.rs        DD-Schreiben und Verifizieren
  src/iso9660/        ISO 9660 mit Rock Ridge und Joliet lesen, UDF für Windows-ISOs
  src/partition.rs    MBR und GPT planen und schreiben
  src/bootcode.rs     Kleiner BIOS-Bootcode, der einen Hinweis ausgibt
  src/filesystem/     Eigene Schreiber für FAT32, NTFS (ntfs/) und exFAT (exfat/), leeres
                      ext2/3/4 zum Formatieren und für Persistenz (ext/), Lesen zum Prüfen
                      (fatfs, ntfs-Crate, eigener exFAT-Leser) hinter TreeReader,
                      Partitionsausschnitt
  src/aligned.rs      Blockweise ausgerichteter Zugriff (rohe Laufwerke unter Windows und macOS)
  src/surface.rs      Blockprüfung und Kapazitätsprobe
  src/syslinux.rs     SYSLINUX auf FAT32 installieren (aus syslxmod.c und setadv.c übertragen)
  src/grub2.rs        GRUB-Version eines ISOs erkennen, boot.img und core.img für den BIOS-Start
  src/grub4dos.rs     Lader von Grub4DOS für MBR und die Sektoren dahinter, grldr
  src/freedos.rs      FreeDOS-Dateien, CONFIG.SYS und AUTOEXEC.BAT, Bootcode aus ms-sys
  src/uefi_shell.rs   UEFI-Shell als Standard-Startdatei auf FAT32
  src/secureboot.rs   Authenticode-Hash, Prüfung gegen DBX und SBAT
  src/windows/        Windows-Medien erkennen, NTFS-Bootcode, UEFI:NTFS, autounattend.xml
  assets/             Mitgelieferte Binärdateien (SYSLINUX, FreeDOS, Sperrlisten, NTFS, UEFI:NTFS),
                      Nachweis in THIRD_PARTY.md
  src/progress.rs     Fortschritt und Abbruch
crates/platform/    urbformat-platform: Laufwerkszugriff je Betriebssystem
  src/device.rs       Laufwerksmodell und Schutzregeln
  src/drive_file.rs   Geöffnetes Laufwerk, hält bei Bedarf Sperren (Windows)
  src/linux/          sysfs, mountinfo, udisks2 (ohne Root), direktes Öffnen (mit Root)
  src/windows/        DeviceIoControl, Volumes sperren und aushängen
  src/macos/          diskutil, authopen, /dev/rdiskN
  src/fd_passing.rs   Dateideskriptor über einen Socket empfangen (authopen)
  src/unsupported.rs  Platzhalter für andere Systeme
crates/jobs/        urbformat-jobs: komplette Abläufe für Kommandozeile und Oberfläche
                    (dd, iso, format, check, backup), Ziel öffnen, Synchronisieren,
                    bios.rs entscheidet, ob und wie ein ISO per BIOS startet,
                    iso.rs wählt FAT32 oder NTFS (Windows-ISOs, Dateien über 4 GB),
                    file_system.rs beschreibt die Dateisysteme für ISO-Modus und Formatieren,
                    persistence.rs erkennt casper und Debian live und ergänzt die Kernel-Option
crates/cli/         Kommandozeile, ein Modul je Unterbefehl unter src/commands/
app/src-tauri/      Tauri-Anwendung, nur Brücke zwischen Oberfläche und Jobs
app/ui/             Oberfläche: HTML, eigene Styles unter styles/, Logik unter scripts/,
                    Texte je Sprache unter locales/ (scripts/i18n.js setzt sie ein)
app/ui/vendor/      Unverändert übernommene Fremddateien (urbDesign)
tests/boot/         Test-ISO bauen und Images in QEMU starten (BIOS, UEFI, FreeDOS)
tests/ui/           Oberfläche im Browser mit nachgebildetem Tauri-Backend (serve.py, mock.js)
scripts/            Regelprüfung, Versionen für Releases (release.py) und ihre Tests, Test der
                    Übersetzungen
docs/releases/      Release-Notizen je Version
.github/workflows/  CI (ci.yml), Laufwerkstests (drive-tests.yml), Releases (release.yml)
```

## Oberfläche

- Design-System urbDesign (D-012): Tokens und Komponenten kommen aus `app/ui/vendor/urbdesign/`.
  Eigene Styles benutzen nur semantische Tokens, die Regelprüfung erzwingt das.
- Ebenenfolge `tokens, base, components, app`, festgelegt in `styles/layers.css`.
- Je Bereich ein JavaScript-Modul: `devices.js`, `image.js`, `options.js`, `write.js`, `status.js`,
  `window.js`, `windows.js` (Dialog für die Windows-Anpassungen). `api.js` kapselt Tauri.
- Getestet wird der Ablauf im Browser mit einem nachgebildeten `window.__TAURI__`, weil sich das
  WebKit-Fenster unter Wayland nicht fernsteuern lässt.

## Grundsätze

- **Plattformunabhängiger Kern:** Alles, was nicht zwingend vom Betriebssystem abhängt, liegt im Kern
  und ist auf allen Plattformen identisch.
- **Dünne Plattformschicht:** Laufwerke auflisten, Rechte anfordern, Volumes sperren und aushängen,
  roh lesen und schreiben. Pro Betriebssystem eine Implementierung hinter einer gemeinsamen Schnittstelle.
- **Dateisysteme im Userspace:** Partitionstabellen und Dateisysteme werden direkt auf das Blockgerät
  bzw. in eine Image-Datei geschrieben. Kein Einhängen durch das Betriebssystem, keine Abhängigkeit von
  `mkfs`, `diskutil` oder den Windows-Formatierungsfunktionen. Dadurch verhält sich jede Plattform
  gleich, und alles lässt sich gegen Image-Dateien testen.
- **Minimale Rechte, ohne eigenen Helfer (D-013):** Unter Linux öffnet udisks2 das Laufwerk nach
  Freigabe über polkit, unter macOS authopen. Unter Windows startet die Oberfläche mit
  Administratorrechten, wie Rufus.
- **Planen, dann ausführen:** Aus Image, Laufwerk und Optionen entsteht zuerst ein vollständiger
  Schreibplan. Erst nach Bestätigung führt der Helfer ihn aus. So lässt sich der Plan anzeigen, testen
  und im Trockenlauf prüfen.

## Schichten

```
 Oberfläche (GUI)          Kommandozeile (CLI)
          \                    /
           Anwendungsschicht
     (Jobs, Fortschritt, Einstellungen)
                  |
   Kern: Image-Analyse, Schreibplan, Prüfsummen,
         Bad-Blocks, Secure-Boot-Prüfung
                  |
   Formate: Partitionen (MBR, GPT), Dateisysteme
   (FAT, exFAT, NTFS, UDF, ext), ISO 9660/UDF lesen,
   komprimierte Streams, VHD/VHDX, WIM, autounattend.xml
                  |
   Plattformschicht: Laufwerke, Rechte, Sperren, Roh-I/O
     (Windows | macOS | Linux)
                  |
   Rechte: udisks2/polkit | authopen | Administrator
```

## Module

| Modul | Aufgabe |
|---|---|
| `image` | Image-Typ erkennen, Inhalt lesen (ISO 9660, UDF, El Torito, komprimierte Formate, VHD/VHDX) |
| `detect` | Bootloader, Distribution und Windows-Version im Image erkennen, Voreinstellungen ableiten |
| `plan` | Schreibplan erstellen: Partitionen, Dateisysteme, Dateien, Bootcode, Zusatzdateien |
| `partition` | MBR und GPT lesen und schreiben |
| `fs` | Dateisysteme formatieren und Dateien hineinschreiben, je Dateisystem ein Untermodul |
| `boot` | Bootcode und Bootloader installieren (Syslinux, GRUB, Grub4DOS, FreeDOS, UEFI) |
| `windows` | Windows-Medien erkennen, Bootcode und UEFI:NTFS, `autounattend.xml` erzeugen |
| `verify` | Prüfsummen, Bad-Blocks-Test, Kapazitätstest, Secure-Boot-Prüfung (DBX, SBAT) |
| `backup` | Laufwerk als DD, VHD, VHDX oder ISO sichern |
| `platform` | Laufwerke auflisten, Rechte, Sperren und Aushängen, Roh-I/O pro Betriebssystem |
| `app` | Jobs, Fortschritt, Abbruch, Einstellungen, Log; gemeinsame Basis von GUI und CLI |
| `cli` | Kommandozeile |
| `ui` | Grafische Oberfläche, Styles ausschließlich in eigenen CSS-Dateien |
| `i18n` | Übersetzungen |

## Sicherheitsregeln für Laufwerke

- Systemlaufwerke und Laufwerke mit eingehängtem System- oder Home-Verzeichnis sind nie auswählbar.
- Unmittelbar vor dem Schreiben wird das Ziellaufwerk erneut geprüft (Größe, Seriennummer, Pfad),
  damit kein zwischenzeitlich getauschtes Laufwerk überschrieben wird.
- Vor dem Schreiben eine Bestätigung mit Laufwerksname, Größe und Hinweis auf Datenverlust.

## Externe Bausteine (Kandidaten)

Alle Bausteine müssen mit der GPLv3 vereinbar sein. Herkunft übernommener Dateien steht in `THIRD_PARTY.md`.

| Baustein | Zweck | Lizenz |
|---|---|---|
| GRUB, Syslinux, Grub4DOS, FreeDOS | Bootloader, werden als Binärdateien mitgeliefert | GPL |
| wimlib | WIM lesen oder anpassen (nicht nötig, solange install.wim unverändert auf NTFS landet) | LGPLv3+ bzw. GPLv3+ |
| ntfs-3g (mkntfs) | Vorlage für den eigenen NTFS-Schreiber, feste Inhalte der Systemdateien (D-018) | GPLv2+ |
| ntfs-Crate | NTFS lesen, prüft den eigenen Schreiber | MIT oder Apache-2.0 |
| libext2fs (e2fsprogs) | ext2/3/4 schreiben | LGPLv2 (Bibliothek) |
| Rufus | Vorlage und Codequelle für Erkennung, Sonderfälle, Windows-Anpassungen, Secure-Boot-Prüfung, Übersetzungen | GPLv3 |
| UEFI:NTFS | UEFI-Boot von NTFS-Laufwerken, wird als Binärdatei mitgeliefert | GPLv2+ |
| eigene Implementierung | FAT32, NTFS, exFAT, MBR/GPT, ISO 9660 und UDF lesen | GPLv3+ |
