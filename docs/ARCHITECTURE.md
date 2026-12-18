# Architektur

Entwurf. Die konkrete Ordnerstruktur folgt, sobald der Tech-Stack feststeht (siehe `DECISIONS.md`).

## Grundsätze

- **Plattformunabhängiger Kern:** Alles, was nicht zwingend vom Betriebssystem abhängt, liegt im Kern
  und ist auf allen Plattformen identisch.
- **Dünne Plattformschicht:** Laufwerke auflisten, Rechte anfordern, Volumes sperren und aushängen,
  roh lesen und schreiben. Pro Betriebssystem eine Implementierung hinter einer gemeinsamen Schnittstelle.
- **Dateisysteme im Userspace:** Partitionstabellen und Dateisysteme werden direkt auf das Blockgerät
  bzw. in eine Image-Datei geschrieben. Kein Einhängen durch das Betriebssystem, keine Abhängigkeit von
  `mkfs`, `diskutil` oder den Windows-Formatierungsfunktionen. Dadurch verhält sich jede Plattform
  gleich, und alles lässt sich gegen Image-Dateien testen.
- **Minimale Rechte:** Nur der privilegierte Helfer hat Schreibzugriff auf Laufwerke. Oberfläche und
  Kommandozeile laufen ohne erhöhte Rechte.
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
   Privilegierter Helfer (eigener Prozess)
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
| `windows` | WIM aufteilen oder anpassen, `autounattend.xml` erzeugen |
| `verify` | Prüfsummen, Bad-Blocks-Test, Kapazitätstest, Secure-Boot-Prüfung (DBX, SBAT) |
| `backup` | Laufwerk als DD, VHD, VHDX oder ISO sichern |
| `platform` | Laufwerke auflisten, Rechte, Sperren und Aushängen, Roh-I/O pro Betriebssystem |
| `helper` | Privilegierter Prozess: nimmt einen Schreibplan an, prüft ihn und führt ihn aus |
| `app` | Jobs, Fortschritt, Abbruch, Einstellungen, Log; gemeinsame Basis von GUI und CLI |
| `cli` | Kommandozeile |
| `ui` | Grafische Oberfläche, Styles ausschließlich in eigenen CSS-Dateien |
| `i18n` | Übersetzungen |

## Sicherheitsregeln für Laufwerke

- Systemlaufwerke und Laufwerke mit eingehängtem System- oder Home-Verzeichnis sind nie auswählbar.
- Der Helfer prüft das Ziellaufwerk unmittelbar vor dem Schreiben erneut (Größe, Seriennummer, Pfad),
  damit kein zwischenzeitlich getauschtes Laufwerk überschrieben wird.
- Vor dem Schreiben eine Bestätigung mit Laufwerksname, Größe und Hinweis auf Datenverlust.
- Der Helfer nimmt nur Schreibpläne an, keine beliebigen Befehle.

## Externe Bausteine (Kandidaten)

Alle Bausteine müssen mit der GPLv3 vereinbar sein. Herkunft übernommener Dateien steht in `THIRD_PARTY.md`.

| Baustein | Zweck | Lizenz |
|---|---|---|
| GRUB, Syslinux, Grub4DOS, FreeDOS | Bootloader, werden als Binärdateien mitgeliefert | GPL |
| wimlib | WIM lesen, aufteilen, anpassen | LGPLv3+ bzw. GPLv3+ |
| libntfs-3g | NTFS ohne Einhängen schreiben | GPLv2+ |
| libext2fs (e2fsprogs) | ext2/3/4 schreiben | LGPLv2 (Bibliothek) |
| Rufus | Vorlage und Codequelle für Erkennung, Sonderfälle, Windows-Anpassungen, Secure-Boot-Prüfung, Übersetzungen | GPLv3 |
| UEFI:NTFS | UEFI-Boot von NTFS-Laufwerken, wird als Binärdatei mitgeliefert | GPLv2+ |
| eigene Implementierung | FAT/FAT32, exFAT, MBR/GPT, ISO 9660 lesen | GPLv3+ |
