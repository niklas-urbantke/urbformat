#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks the project rules that can be verified mechanically.

Runs as a git hook (pre-commit, commit-msg) and later in CI.
The rules themselves are described in CLAUDE.md.

Usage:
    check_rules.py --staged             check the files staged for commit
    check_rules.py --all                check all tracked files
    check_rules.py --commit-msg FILE    check a commit message
    check_rules.py FILE [FILE ...]      check the given files
"""

import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import PurePosixPath

# Alle Sonderzeichen stehen hier bewusst als Escape-Sequenz, damit die
# Datei sich nicht selbst als Regelverstoß meldet.

# Gedankenstriche aller Art. Der normale Bindestrich (-) bleibt erlaubt.
DASH_PATTERN = re.compile("[\u2012\u2013\u2014\u2015]")

# Typische Spuren falsch dekodierter Umlaute (UTF-8 als Latin-1 gelesen).
MOJIBAKE_PATTERN = re.compile(
    "\u00c3[\u00a4\u00b6\u00bc\u0084\u2013\u0096\u0153\u009c\u0178\u009f\u00a9]"
)

# Korrekte Schreibweisen. Die verbotenen Ersatzschreibweisen (ae, oe, ue, ss)
# werden daraus abgeleitet, damit sie nirgends im Klartext stehen müssen.
UMLAUT_WORDS = [
    "für", "über", "können", "müssen", "möglich", "während", "ändern",
    "Änderung", "nächste", "später", "Größe", "zurück", "früh", "gemäß",
    "Schlüssel", "prüfen", "Prüfung", "Lösung", "hinzufügen",
    "ausführen", "Überblick", "unterstützt", "benötigt", "Verfügbar",
]

TRANSLITERATION = str.maketrans({
    "ä": "ae", "ö": "oe", "ü": "ue", "Ä": "Ae", "Ö": "Oe", "Ü": "Ue", "ß": "ss",
})


def _build_umlaut_patterns():
    patterns = []
    for word in UMLAUT_WORDS:
        substitute = word.translate(TRANSLITERATION)
        pattern = re.compile(r"\b" + re.escape(substitute) + r"\w*", re.IGNORECASE)
        patterns.append((pattern, word))
    return patterns


UMLAUT_PATTERNS = _build_umlaut_patterns()

# Emoji und Piktogramme, die in Markdown-Dateien nichts verloren haben.
EMOJI_PATTERN = re.compile(
    "[\U0001F000-\U0001FAFF\u2600-\u27bf\u2b50\u2b55\ufe0f\u200d]"
)

# Inline-Styles: Styling gehört in eigene CSS-Dateien.
MARKUP_EXTENSIONS = {".html", ".htm", ".vue", ".svelte", ".jsx", ".tsx"}
SCRIPT_EXTENSIONS = {".js", ".mjs", ".ts", ".jsx", ".tsx", ".vue", ".svelte"}
CODE_EXTENSIONS = SCRIPT_EXTENSIONS | {".rs", ".py", ".c", ".h", ".cpp", ".hpp", ".swift", ".kt"}

MARKUP_STYLE_PATTERNS = [
    re.compile(r"\bstyle\s*=", re.IGNORECASE),
    re.compile(r"<style\b", re.IGNORECASE),
]
SCRIPT_STYLE_PATTERNS = [
    re.compile(r"\.style\s*(\.\w+)?\s*=(?!=)"),
    re.compile(r"setAttribute\(\s*['\"]style['\"]"),
    re.compile(r"\bcssText\b"),
]
# CSS, das als String-Literal direkt im Code steht (GTK, Qt).
CODE_STYLE_PATTERNS = [
    re.compile(r"load_from_(string|data)\s*\(\s*(r#*)?[\"']"),
    re.compile(r"setStyleSheet\s*\(\s*[\"']"),
]

# Regeln des Design-Systems urbDesign für eigene Stylesheets: nur semantische
# Tokens, keine Primitive (--urb-*), keine rohen Farben, keine background-Kurzform.
DESIGN_TOKEN_PATTERNS = [
    (re.compile(r"--urb-"), "Primitiv-Token (--urb-*) benutzt, nur semantische Tokens verwenden"),
    (re.compile(r":[^;{]*#[0-9a-fA-F]{3,8}\b"), "roher Farbwert (#hex), semantisches Token verwenden"),
    (re.compile(r"\b(rgba?|hsla?)\("), "roher Farbwert (rgb/hsl), semantisches Token verwenden"),
    (re.compile(r"(?<![-\w])background\s*:"), "background-Kurzform, background-color oder background-image verwenden"),
]

# Unverändert übernommene Fremddateien werden nicht geprüft.
VENDOR_DIRECTORY = "vendor"

# Hinweise auf KI-Urheberschaft in Commit-Messages.
COMMIT_ATTRIBUTION_PATTERNS = [
    re.compile(r"co-authored-by", re.IGNORECASE),
    re.compile(r"anthropic", re.IGNORECASE),
    re.compile(r"generated with", re.IGNORECASE),
    re.compile(r"\bclaude\b(?!\.md)", re.IGNORECASE),
]

BINARY_EXTENSIONS = {
    ".png", ".jpg", ".jpeg", ".gif", ".ico", ".icns", ".webp", ".bmp",
    ".iso", ".img", ".bin", ".zip", ".gz", ".xz", ".zst", ".7z",
    ".exe", ".dll", ".so", ".dylib", ".efi", ".ttf", ".otf", ".woff", ".woff2",
}


@dataclass
class Violation:
    path: str
    line: int
    message: str

    def __str__(self):
        return f"{self.path}:{self.line}: {self.message}"


def check_text(path, text):
    """Prüft den Inhalt einer Textdatei und liefert alle Verstöße."""
    violations = []
    suffix = PurePosixPath(path).suffix.lower()
    is_markdown = suffix in {".md", ".markdown"}

    for number, line in enumerate(text.splitlines(), start=1):
        def report(message):
            violations.append(Violation(path, number, message))

        if DASH_PATTERN.search(line):
            report("Gedankenstrich (U+2012 bis U+2015) gefunden, Bindestrich oder Umformulierung verwenden")
        if MOJIBAKE_PATTERN.search(line):
            report("falsch kodierter Umlaut gefunden")
        for pattern, correct in UMLAUT_PATTERNS:
            match = pattern.search(line)
            if match:
                report(f"Ersatzschreibweise '{match.group(0)}' gefunden, korrekt: '{correct}'")
        if is_markdown and EMOJI_PATTERN.search(line):
            report("Emoji in Markdown-Datei gefunden")
        if suffix in MARKUP_EXTENSIONS:
            for pattern in MARKUP_STYLE_PATTERNS:
                if pattern.search(line):
                    report("Inline-Style im Markup gefunden, CSS in eigene Datei auslagern")
        if suffix in SCRIPT_EXTENSIONS:
            for pattern in SCRIPT_STYLE_PATTERNS:
                if pattern.search(line):
                    report("Style wird per Script gesetzt, stattdessen CSS-Klasse verwenden")
        if suffix in CODE_EXTENSIONS:
            for pattern in CODE_STYLE_PATTERNS:
                if pattern.search(line):
                    report("CSS als String im Code gefunden, in eigene Datei auslagern")
        if suffix == ".css":
            for pattern, message in DESIGN_TOKEN_PATTERNS:
                if pattern.search(line):
                    report(message)

    return violations


def check_commit_message(text):
    """Prüft eine Commit-Message. Kommentarzeilen von git werden ignoriert."""
    lines = [line for line in text.splitlines() if not line.startswith("#")]
    violations = check_text("COMMIT_EDITMSG", "\n".join(lines))
    for number, line in enumerate(lines, start=1):
        for pattern in COMMIT_ATTRIBUTION_PATTERNS:
            if pattern.search(line):
                violations.append(Violation("COMMIT_EDITMSG", number, "KI-Kennzeichnung in Commit-Message gefunden"))
                break
    return violations


def decode(path, data):
    """Liefert den Text oder None bei Binärdateien. Ungültiges UTF-8 ist ein Verstoß."""
    if PurePosixPath(path).suffix.lower() in BINARY_EXTENSIONS or b"\0" in data:
        return None, []
    try:
        return data.decode("utf-8"), []
    except UnicodeDecodeError as error:
        return None, [Violation(path, 0, f"kein gültiges UTF-8 ({error.reason})")]


def git_output(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True).stdout


def staged_files():
    names = git_output("diff", "--cached", "--name-only", "--diff-filter=ACMR", "-z")
    return [name for name in names.decode("utf-8").split("\0") if name]


def tracked_files():
    names = git_output("ls-files", "-z")
    return [name for name in names.decode("utf-8").split("\0") if name]


def is_vendored(path):
    return VENDOR_DIRECTORY in PurePosixPath(path).parts


def check_files(paths, read):
    violations = []
    for path in paths:
        if is_vendored(path):
            continue
        text, errors = decode(path, read(path))
        violations.extend(errors)
        if text is not None:
            violations.extend(check_text(path, text))
    return violations


def read_staged(path):
    # Geprüft wird der Stand im Index, nicht die Arbeitskopie.
    return git_output("show", f":{path}")


def read_disk(path):
    with open(path, "rb") as handle:
        return handle.read()


def main(argv):
    if not argv:
        print(__doc__)
        return 2

    if argv[0] == "--commit-msg" and len(argv) == 2:
        with open(argv[1], encoding="utf-8") as handle:
            violations = check_commit_message(handle.read())
    elif argv[0] == "--staged":
        violations = check_files(staged_files(), read_staged)
    elif argv[0] == "--all":
        violations = check_files(tracked_files(), read_disk)
    else:
        violations = check_files(argv, read_disk)

    for violation in violations:
        print(violation, file=sys.stderr)
    if violations:
        print(f"\n{len(violations)} Regelverstoß/-verstöße gefunden, siehe CLAUDE.md.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
