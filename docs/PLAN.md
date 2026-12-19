# Plan

## Ziel

urbformat erstellt bootfähige USB-Laufwerke aus ISO- und Disk-Images und formatiert Laufwerke.
Die Software läuft auf **Windows, macOS und Linux** mit demselben Funktionsumfang, soweit das
jeweilige Betriebssystem es zulässt.

Der Funktionsumfang orientiert sich an [Rufus](https://github.com/pbatard/rufus) (Stand: Version 4.16).
Code aus Rufus darf übernommen und angepasst werden. Das Projekt steht deshalb wie Rufus unter der
GPLv3. Rufus ist allerdings stark auf die Windows-API zugeschnitten. Übernommen werden vor allem die
plattformunabhängigen Teile: Erkennung von Images und Bootloadern, Sonderfälle einzelner Distributionen,
Windows-Anpassungen, Secure-Boot-Prüfung, Übersetzungen und Bootcode-Daten.

## Zielplattformen

| Plattform | Architekturen | Anmerkung |
|---|---|---|
| Windows 10 und 11 | x64, ARM64 | Start mit Administratorrechten (UAC) |
| macOS (aktuelle Versionen) | Apple Silicon, Intel | Laufwerkszugriff nur mit Administratorrechten, Signierung und Notarisierung nötig |
| Linux | x86_64, aarch64 | Rechte über polkit, Pakete als AppImage, Flatpak und .deb/.rpm (noch offen) |

## Funktionsumfang

### Images und Modi

- ISO-Images im ISO-Modus (Dateien extrahieren) und im DD-Modus (ISOHybrid, 1:1 schreiben)
- Disk-Images (DD/Raw), auch komprimiert: gz, xz, bz2, zstd, zip
- VHD und VHDX als Quelle
- Erkennung von Image-Typ, Bootloadern und Windows-Version, damit sinnvolle Voreinstellungen gewählt werden

### Laufwerke und Partitionierung

- Partitionsschema MBR oder GPT, Zielsystem BIOS, UEFI oder beides (wo möglich)
- Dateisysteme: FAT, FAT32 (auch über 32 GB), NTFS, exFAT, UDF, ext2, ext3, ext4
- Volume-Name, Clustergröße, Schnell- oder vollständige Formatierung
- Optional auch externe Festplatten anzeigen (standardmäßig nur Wechseldatenträger)
- Systemlaufwerke werden immer ausgeschlossen

### Bootloader

- Syslinux und GRUB (für Linux-ISOs, passende Versionen werden mitgeliefert oder nachgeladen)
- Grub4DOS
- FreeDOS als Standard für DOS-Bootsticks
- UEFI-Boot von NTFS über UEFI:NTFS (als Binärdatei mitgeliefert)

### Windows-Installationsmedien

- Windows-Installationssticks aus offiziellen ISOs
- `install.wim` über 4 GB: Aufteilen für FAT32 oder NTFS mit UEFI-Boot
- Windows-11-Optionen über `autounattend.xml`: ohne TPM, Secure Boot und RAM-Prüfung, lokales Konto
  statt Microsoft-Konto, Datenschutzoptionen, Regionaleinstellungen, BitLocker-Automatik aus,
  Entfernen vorinstallierter Zusatzprogramme, unbeaufsichtigte Installation
- Windows To Go: offen, siehe `DECISIONS.md`

### Linux-Live-Sticks

- Persistenz-Partition für Ubuntu, Debian, Linux Mint und verwandte Distributionen

### Prüfen und Sichern

- Prüfsummen MD5, SHA-1, SHA-256 und SHA-512 des gewählten Images
- Bad-Blocks-Test mit mehreren Durchläufen, Erkennung gefälschter Sticks (falsche Kapazität)
- Laufwerk als DD-, VHD-, VHDX- oder ISO-Image sichern
- Secure-Boot-Prüfung der Bootloader gegen die aktuellen DBX- und SBAT-Sperrlisten
- Download der UEFI-Shell als ISO

### Bedienung

- Grafische Oberfläche und Kommandozeile mit demselben Funktionsumfang
- Mehrsprachig (Start: Englisch und Deutsch), heller und dunkler Modus
- Ausführliches Log, Fortschrittsanzeige mit geschätzter Restzeit
- Update-Prüfung

## Bewusst gestrichen

| Funktion | Grund |
|---|---|
| Download von Windows-ISOs | Bricht häufig, Microsoft blockiert automatisierte Downloads |
| MS-DOS-Bootstick | Systemdateien stammen aus Windows und dürfen nicht weitergegeben werden. FreeDOS deckt den Bedarf ab |
| ReFS | Kein Nutzen auf USB-Laufwerken, außerhalb von Windows nicht formatierbar |
| FFU-Images | Proprietäres Microsoft-Format ohne freie Werkzeuge |

## Plattformunterschiede

- **Rechte:** Die Oberfläche läuft ohne erhöhte Rechte. Ein kleiner privilegierter Helfer schreibt auf
  die Laufwerke. Windows: UAC. macOS: privilegierter Helfer bzw. `authopen`. Linux: polkit.
- **Laufwerkszugriff:** Windows sperrt und hängt Volumes vor dem Schreiben aus
  (`\\.\PhysicalDriveN`). macOS hängt per `diskutil unmountDisk` aus und schreibt auf `/dev/rdiskN`.
  Linux hängt über udisks2 aus und schreibt auf das Blockgerät.
- **Dateisysteme:** Damit alle drei Plattformen gleich arbeiten, schreiben wir Dateisysteme direkt
  auf das Laufwerk, ohne sie vom Betriebssystem einhängen zu lassen (siehe `ARCHITECTURE.md`).
- **Signierung:** macOS braucht eine Developer-ID-Signatur mit Notarisierung, unter Windows vermeidet
  eine Authenticode-Signatur SmartScreen-Warnungen. Beides kostet Geld und ist noch offen.

## Phasen

| Phase | Inhalt |
|---|---|
| 0 | Tech-Stack festlegen, Projektgerüst, Build und Tests für alle drei Plattformen in der CI |
| 1 | Laufwerkserkennung mit Schutzregeln, Rechte ohne Root-Start (D-013), DD-Modus, Prüfsummen, Kommandozeile |
| 2 | ISO-Modus für Linux-ISOs, MBR/GPT, alle Dateisysteme, Syslinux und GRUB, Persistenz |
| 3 | Windows-Installationsmedien, UEFI-Boot von NTFS, Windows-11-Optionen |
| 4 | Bad-Blocks-Test, Images sichern, Secure-Boot-Prüfung, FreeDOS, Grub4DOS, UEFI-Shell |
| 5 | Grafische Oberfläche fertigstellen, Übersetzungen, Pakete und Releases für alle Plattformen |
| 6 | Optional: Windows To Go |

Den ersten Meilenstein bilden die Phasen 0 bis 2 (D-011).

## Teststrategie

- Unit-Tests für die plattformunabhängigen Bausteine (Partitionstabellen, Dateisysteme, Image-Erkennung)
- Integrationstests gegen Image-Dateien statt echter Laufwerke, damit sie in der CI laufen
- Boot-Tests: erzeugte Images automatisch in QEMU starten, mit OVMF (UEFI) und SeaBIOS (BIOS)
- Plattformtests für Laufwerkszugriff und Rechte auf allen drei Betriebssystemen
