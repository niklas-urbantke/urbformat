#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Versionen für Releases nach CalVer (JAHR.MONAT.TAG, ohne führende Nullen).

    release.py version [DATUM]   setzt die Version in Cargo.toml und tauri.conf.json,
                                 ohne Datum die von heute
    release.py check TAG         prüft vor einem Release, ob Tag, Versionen und
                                 Release-Notizen zusammenpassen (für die CI)

Ohne führende Nullen bleibt die Version gültiges SemVer, das Cargo und Tauri verlangen.
"""

import datetime
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARGO = ROOT / "Cargo.toml"
TAURI = ROOT / "app" / "src-tauri" / "tauri.conf.json"
NOTES = ROOT / "docs" / "releases"

# Nur die Version im Abschnitt [workspace.package], nicht die der Abhängigkeiten.
CARGO_VERSION = re.compile(r'(\[workspace\.package\][^\[]*?\nversion = ")([^"]+)(")', re.S)


def calver(date: datetime.date) -> str:
    return f"{date.year}.{date.month}.{date.day}"


def cargo_version(text: str) -> str:
    match = CARGO_VERSION.search(text)
    if not match:
        raise ValueError("no version in [workspace.package]")
    return match.group(2)


def set_cargo_version(text: str, version: str) -> str:
    cargo_version(text)
    return CARGO_VERSION.sub(lambda m: m.group(1) + version + m.group(3), text, count=1)


def set_tauri_version(text: str, version: str) -> str:
    # Nur die eine Zeile ersetzen, damit die Formatierung der Datei bleibt.
    new, count = re.subn(r'^(  "version": ")[^"]+(",)$', lambda m: m.group(1) + version + m.group(2), text, count=1, flags=re.M)
    if count != 1:
        raise ValueError("no top-level version in tauri.conf.json")
    return new


def problems(tag: str, cargo_text: str, tauri_text: str, notes: Path) -> list[str]:
    found = []
    if not re.fullmatch(r"v\d{4}\.[1-9]\d?\.[1-9]\d?", tag):
        found.append(f"tag {tag} is not vYEAR.MONTH.DAY")
    version = tag.removeprefix("v")
    if cargo_version(cargo_text) != version:
        found.append(f"Cargo.toml has version {cargo_version(cargo_text)}, the tag says {version}")
    if json.loads(tauri_text).get("version") != version:
        found.append(f"tauri.conf.json has version {json.loads(tauri_text).get('version')}, the tag says {version}")
    if not (notes / f"{version}.md").is_file():
        found.append(f"release notes docs/releases/{version}.md are missing")
    return found


def main(args: list[str]) -> int:
    if args[:1] == ["version"] and len(args) <= 2:
        date = datetime.date.fromisoformat(args[1]) if len(args) == 2 else datetime.date.today()
        version = calver(date)
        CARGO.write_text(set_cargo_version(CARGO.read_text(encoding="utf-8"), version), encoding="utf-8")
        TAURI.write_text(set_tauri_version(TAURI.read_text(encoding="utf-8"), version), encoding="utf-8")
        print(version)
        return 0
    if args[:1] == ["check"] and len(args) == 2:
        found = problems(args[1], CARGO.read_text(encoding="utf-8"), TAURI.read_text(encoding="utf-8"), NOTES)
        for problem in found:
            print(problem, file=sys.stderr)
        return 1 if found else 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
