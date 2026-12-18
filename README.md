# urbformat

Werkzeug zum Erstellen bootfähiger USB-Laufwerke für Windows, macOS und Linux.

urbformat schreibt ISO- und Disk-Images auf USB-Laufwerke, erstellt Installationssticks für Windows und
Linux, formatiert Laufwerke und prüft sie auf Fehler. Funktionsumfang und Teile des Codes stammen aus
[Rufus](https://github.com/pbatard/rufus) von Pete Batard. urbformat bringt diesen Funktionsumfang auf
alle drei Plattformen.

| Hell | Dunkel |
|---|---|
| ![Hauptfenster von urbformat im hellen Design](docs/screenshots/main-window.png) | ![Hauptfenster von urbformat im dunklen Design](docs/screenshots/main-window-dark.png) |

## Status

Frühe Entwicklung. Funktionsfähig sind bisher:

- Laufwerkserkennung unter Linux mit Schutz von System- und Backup-Laufwerken
- Erkennung von Images: ISO 9660, ISOHybrid, El Torito, MBR, GPT und komprimierte Images
- Schreiben im DD-Modus über die Kommandozeile, auch aus gz, xz, bz2 und zstd, mit Verifizierung
- Prüfsummen MD5, SHA-1, SHA-256 und SHA-512
- Grafische Oberfläche mit eigener Titelleiste, hellem und dunklem Design, Laufwerksliste,
  Image-Erkennung und Prüfsummen

Schreiben aus der Oberfläche, der ISO-Modus sowie Windows und macOS folgen. Den genauen Stand
beschreibt [docs/STATUS.md](docs/STATUS.md), den geplanten Funktionsumfang [docs/PLAN.md](docs/PLAN.md).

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
sudo urbformat write ubuntu.iso /dev/sdX --verify
```

`write` fragt vor dem Überschreiben nach und verweigert Systemlaufwerke. Feste Laufwerke und externe
Festplatten sind nur mit `--include-fixed` erlaubt. Statt eines Laufwerks kann auch eine Datei als Ziel
angegeben werden.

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

## Lizenz

GNU General Public License Version 3, siehe [LICENSE](LICENSE). Übernommener Code anderer Projekte
behält die Copyright-Hinweise seiner Autoren, eine Übersicht steht in [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).
