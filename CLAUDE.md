# urbformat

Plattformübergreifendes Werkzeug (Windows, macOS, Linux) zum Erstellen bootfähiger USB-Laufwerke.
Funktionsvorbild ist Rufus. Code aus Rufus darf übernommen werden, das Projekt steht wie Rufus unter der GPLv3.

**Einstieg in jede neue Session: zuerst `docs/STATUS.md` lesen.**

## Wissen liegt im Repo, nicht im Chat

Jede neue Session muss allein aus dem Repo wissen, wo das Projekt steht. Deshalb:

- `docs/STATUS.md`: aktueller Stand und nächster Schritt. Bei jeder Änderung mit aktualisieren.
- `docs/PLAN.md`: Funktionsumfang, Plattformen, Phasen.
- `docs/ARCHITECTURE.md`: Aufbau der Software und wo was hingehört.
- `docs/THIRD_PARTY.md`: Herkunft und Lizenz übernommenen Codes und mitgelieferter Binärdateien.
- `docs/DECISIONS.md`: alle Entscheidungen mit Datum und Begründung, dazu die offenen Fragen.
  Neue Entscheidungen des Nutzers sofort dort eintragen.

## Git

- Rein lokal arbeiten. Gepusht wird nur, wenn der Nutzer den Push ausdrücklich anordnet.
- Remote `origin`: https://github.com/niklas-urbantke/urbformat (öffentlich, Standard-Branch `main`).
  Alles, was gepusht wird, ist damit öffentlich sichtbar.
- Volle automatische Commit-Freigabe (vom Nutzer am 2026-12-19 erteilt): selbstständig committen,
  ohne vorher zu fragen, in sinnvollen kleinen Schritten, je Thema ein Commit. Sie gilt nur für
  Commits, nicht für Push, Release oder neue Branches auf einem Remote. Am Ende einer Anfrage
  zeigen, welche Commits entstanden sind (Message und Dateien).
- Mehrzeilige Commit-Messages in eine Datei schreiben und mit `git commit -F <datei>` committen.
- Keine KI-Kennzeichnung, nirgends: kein `Co-Authored-By`, keine Claude- oder Anthropic-Zeile, weder in
  Commits noch in Code, README oder Release-Texten. Autor ist immer die Git-Identität des Nutzers.
- Nach jeder Anfrage, bei der Änderungen umgesetzt wurden, den Nutzer fragen, wie es weitergeht:
  1. Lokal belassen
  2. Git push (nur)
  3. Release bauen auf Git
  4. Auf neuen Branch pushen
  5. Sonstiges (selbst eintragen)
- Vor jedem Push die README aktualisieren, inklusive aktueller Screenshots.
- Nach jedem GitHub-Release die Artefakte und Caches der GitHub Actions löschen. Die Dateien am
  Release selbst bleiben (Annahme, Bestätigung offen, siehe `docs/DECISIONS.md`).
- Nach dem Klonen die Hooks aktivieren: `git config core.hooksPath .githooks`

## Code

- Bezeichner (Funktionen, Variablen, Typen, Dateinamen) auf Englisch. Kommentare dürfen deutsch sein.
- Natürlich kommentieren: erklären, warum etwas so gelöst ist, nicht jede Zeile nacherzählen.
- Klare Architektur nach `docs/ARCHITECTURE.md`, kein Spaghetti-Code. Thematisch zusammengehörige
  Funktionsbausteine in eigene Dateien auslagern, wenn es sinnvoll ist.
- Keine Inline-Styles. CSS und Vergleichbares immer in eigenen Dateien.
- Tests schreiben, wo sie sinnvoll sind.
- Code aus Rufus (und anderer GPL-kompatibler Software) darf übernommen werden. Dabei gilt:
  Copyright-Hinweise und Lizenzkopf der Originaldatei bleiben erhalten, geänderte Dateien bekommen einen
  Hinweis auf die Änderung mit Datum, und die Herkunft wird in `docs/THIRD_PARTY.md` eingetragen.
- Den Namen Rufus und sein Logo nicht für das Projekt verwenden, damit keine Verwechslung entsteht.
- Neue eigene Dateien bekommen den Lizenzkopf `SPDX-License-Identifier: GPL-3.0-or-later`.

## Texte (Code, Doku, README, Commits, Oberfläche)

- Keine Gedankenstriche (U+2013 und U+2014). Der normale Bindestrich ist erlaubt.
- Umlaute und ß immer korrekt schreiben, keine Ersatzschreibweisen. Alle Textdateien in UTF-8.
- README ohne Emoji und immer mit Screenshots.
- Sachlich formulieren, keine Werbesätze nach dem Muster „Eine Anwendung - unbegrenzte Möglichkeiten“.

## Prüfungen

Rust-Code: `cargo test --workspace` und `cargo clippy --workspace --all-targets` müssen ohne Fehler
und Warnungen durchlaufen.

Die maschinell prüfbaren Regeln prüft `scripts/check_rules.py`, automatisch über die Git-Hooks:

```bash
python3 scripts/check_rules.py --all
```

```bash
python3 -m unittest discover -s scripts/tests
```
