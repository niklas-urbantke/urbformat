# SPDX-License-Identifier: GPL-3.0-or-later
"""Prüft die Übersetzungen der Oberfläche: beide Sprachen haben dieselben
Schlüssel mit denselben Platzhaltern, und jeder Schlüssel, den HTML oder
Skripte verwenden, existiert.

Ausführen mit: python3 -m unittest discover -s scripts/tests
"""

import re
import unittest
from pathlib import Path

UI = Path(__file__).resolve().parents[2] / "app" / "ui"
ENTRY = re.compile(r'^\s*"([\w.]+)":\s*"((?:[^"\\]|\\.)*)",?\s*$', re.MULTILINE)
PLACEHOLDER = re.compile(r"\{(\w+)\}")


def load(language):
    text = (UI / "locales" / f"{language}.js").read_text(encoding="utf-8")
    return dict(ENTRY.findall(text))


def used_keys():
    html = (UI / "index.html").read_text(encoding="utf-8")
    keys = set(re.findall(r'data-i18n(?:-title|-aria-label)?="([\w.]+)"', html))
    for script in (UI / "scripts").glob("*.js"):
        text = script.read_text(encoding="utf-8")
        keys |= set(re.findall(r'\bt\(\s*"([\w.]+)"', text))
    return keys


class LocaleTests(unittest.TestCase):
    def setUp(self):
        self.german = load("de")
        self.english = load("en")

    def test_files_are_parsed(self):
        self.assertGreater(len(self.german), 100)

    def test_same_keys(self):
        self.assertEqual(set(self.german) - set(self.english), set())
        self.assertEqual(set(self.english) - set(self.german), set())

    def test_same_placeholders(self):
        for key, text in self.german.items():
            with self.subTest(key=key):
                self.assertEqual(set(PLACEHOLDER.findall(text)), set(PLACEHOLDER.findall(self.english.get(key, ""))))

    def test_used_keys_exist(self):
        self.assertEqual(used_keys() - set(self.german), set())


if __name__ == "__main__":
    unittest.main()
