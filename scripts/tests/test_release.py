# SPDX-License-Identifier: GPL-3.0-or-later
import datetime
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import release  # noqa: E402

CARGO = """[workspace]
members = ["crates/core"]

[workspace.package]
version = "0.1.0"
edition = "2024"

[workspace.dependencies]
clap = { version = "4" }
"""

TAURI = """{
  "productName": "urbformat",
  "version": "0.1.0",
  "build": { "frontendDist": "../ui" }
}
"""


class CalverTest(unittest.TestCase):
    def test_has_no_leading_zeros(self):
        self.assertEqual(release.calver(datetime.date(2027, 1, 5)), "2027.1.5")
        self.assertEqual(release.calver(datetime.date(2026, 12, 19)), "2026.12.19")

    def test_sets_only_the_workspace_version(self):
        text = release.set_cargo_version(CARGO, "2026.12.19")
        self.assertIn('version = "2026.12.19"', text)
        self.assertIn('clap = { version = "4" }', text)
        self.assertEqual(release.cargo_version(text), "2026.12.19")

    def test_sets_the_tauri_version(self):
        text = release.set_tauri_version(TAURI, "2026.12.19")
        self.assertIn('  "version": "2026.12.19",', text)

    def test_check_finds_mismatches(self):
        with tempfile.TemporaryDirectory() as notes:
            cargo = release.set_cargo_version(CARGO, "2026.12.19")
            tauri = release.set_tauri_version(TAURI, "2026.12.19")
            self.assertEqual(len(release.problems("v2026.12.19", cargo, tauri, Path(notes))), 1)
            (Path(notes) / "2026.12.19.md").write_text("Notizen")
            self.assertEqual(release.problems("v2026.12.19", cargo, tauri, Path(notes)), [])
            self.assertEqual(len(release.problems("v2026.12.20", cargo, tauri, Path(notes))), 3)
            self.assertTrue(release.problems("v2026.01.05", cargo, tauri, Path(notes)))


if __name__ == "__main__":
    unittest.main()
