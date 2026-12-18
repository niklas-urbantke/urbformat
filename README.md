# urbformat

Werkzeug zum Erstellen bootfähiger USB-Laufwerke für Windows, macOS und Linux.

urbformat schreibt ISO- und Disk-Images auf USB-Laufwerke, erstellt Installationssticks für Windows und
Linux, formatiert Laufwerke und prüft sie auf Fehler. Funktionsumfang und Teile des Codes stammen aus
[Rufus](https://github.com/pbatard/rufus) von Pete Batard. urbformat bringt diesen Funktionsumfang auf
alle drei Plattformen.

## Status

Das Projekt ist in der Planungsphase. Es gibt noch keinen lauffähigen Code.

- Geplanter Funktionsumfang: [docs/PLAN.md](docs/PLAN.md)
- Architektur: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- Entscheidungen und offene Fragen: [docs/DECISIONS.md](docs/DECISIONS.md)
- Aktueller Stand: [docs/STATUS.md](docs/STATUS.md)

## Screenshots

Screenshots folgen, sobald es eine Oberfläche gibt.

## Geplante Funktionen

- ISO-Modus und DD-Modus, auch für komprimierte Images
- Partitionsschema MBR oder GPT für BIOS und UEFI
- Dateisysteme FAT, FAT32, NTFS, exFAT, UDF, ext2, ext3 und ext4
- Windows-Installationssticks mit Optionen für Windows 11 (ohne TPM-Prüfung, lokales Konto)
- Linux-Live-Sticks mit Persistenz
- FreeDOS-Bootsticks
- Prüfsummen, Bad-Blocks-Test und Erkennung gefälschter Sticks
- Laufwerke als Image sichern
- Grafische Oberfläche und Kommandozeile

## Entwicklung

Nach dem Klonen die Git-Hooks aktivieren. Sie prüfen vor jedem Commit die Projektregeln aus
[CLAUDE.md](CLAUDE.md):

```bash
git config core.hooksPath .githooks
```

Prüfungen manuell ausführen (benötigt Python 3):

```bash
python3 scripts/check_rules.py --all
```

```bash
python3 -m unittest discover -s scripts/tests
```

## Lizenz

GNU General Public License Version 3, siehe [LICENSE](LICENSE). Übernommener Code anderer Projekte
behält die Copyright-Hinweise seiner Autoren, eine Übersicht steht in [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).
