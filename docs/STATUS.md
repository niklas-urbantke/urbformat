# Status

Stand: 2026-12-19

## Wo das Projekt steht

Phase 0 ist abgeschlossen, Phase 1 läuft (siehe `PLAN.md`).

Vorhanden:

- Cargo-Workspace mit `crates/core`, `crates/platform`, `crates/cli` und `app/src-tauri`
- Kern: Prüfsummen, Image-Erkennung, Entpacken (gz, xz, bz2, zstd), DD-Schreiben mit
  Sektor-Padding, Löschen alter Backup-GPT und Verifizierung
- Plattformschicht Linux: Laufwerke aus sysfs, Systemlaufwerke werden erkannt (auch über LUKS, LVM,
  Btrfs und Swap), externe USB-Festplatten nur auf Wunsch, Öffnen mit `O_EXCL` und erneuter Prüfung
- Kommandozeile `urbformat` mit `list`, `inspect`, `hash`, `write`
- Oberfläche (Tauri 2, urbDesign, Aufbau nach Rufus): eigene Titelleiste statt Systemrahmen,
  Laufwerksliste, Image-Auswahl mit Erkennung, Prüfsummen. Noch nicht umgesetzte Optionen sind
  sichtbar, aber gesperrt.
- CI-Workflow für Linux, Windows und macOS (`.github/workflows/ci.yml`)
- Gepusht nach `origin/main` (GitHub)
- Regelprüfung per Git-Hook, inzwischen auch für die Token-Regeln von urbDesign

Tests: 35 Rust-Tests, 30 Tests für die Regelprüfung.

## Bekannte Lücken

- Windows und macOS: Plattformschicht ist nur ein Platzhalter (`crates/platform/src/unsupported.rs`)
- Privilegierter Helfer fehlt. Die Kommandozeile muss deshalb mit Root-Rechten laufen, die
  Oberfläche kann noch nicht schreiben.
- ZIP-Archive als Image werden noch nicht unterstützt
- Fortschritt in der Oberfläche nur als unbestimmte Anzeige, kein Prozentwert
- Oberflächentexte sind fest auf Deutsch, die Kommandozeile auf Englisch. Übersetzungen fehlen.
- Abbruch per Strg+C in der Kommandozeile bricht hart ab
- Platzhalter-Icon, kein echtes Logo
- Titelleiste unter Windows und macOS nur über die Plattform-Konfiguration vorbereitet, dort noch
  nicht gesehen. Unter Linux fehlen dem rahmenlosen Fenster Schatten und Ziehkanten zum Vergrößern.

## Nächster Schritt

1. Privilegierter Helfer (Linux zuerst über polkit), damit die Oberfläche schreiben kann
2. Schreiben aus der Oberfläche mit echtem Fortschritt und Abbruch
3. Plattformschicht für Windows und macOS
4. Danach Phase 2: ISO-Modus für Linux-ISOs
