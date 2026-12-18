# Status

Stand: 2026-12-19

## Wo das Projekt steht

Planungsphase. Es gibt noch keinen Anwendungscode.

Erledigt:

- Funktionsumfang geklärt und mit Rufus 4.16 abgeglichen (`PLAN.md`)
- Architektur entworfen (`ARCHITECTURE.md`)
- Gestrichene Funktionen und Arbeitsregeln festgehalten (`DECISIONS.md`, `CLAUDE.md`)
- Lokales Git-Repo mit Hooks, die die prüfbaren Regeln durchsetzen (`scripts/check_rules.py`, mit Tests)
- Lizenz festgelegt: GPLv3, Code aus Rufus darf übernommen werden (D-008)
- Tech-Stack Rust und Tauri 2 (D-010), erster Meilenstein Phasen 0 bis 2 (D-011)

## Nächster Schritt

Phase 0 aus `PLAN.md`: Cargo-Workspace, Tauri-Gerüst, CI für alle drei Plattformen.
