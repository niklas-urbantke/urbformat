# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests für scripts/check_rules.py.

Ausführen mit: python3 -m unittest discover -s scripts/tests
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import check_rules  # noqa: E402

# Verbotene Zeichen und Wörter werden aus Teilen zusammengesetzt,
# damit diese Datei die Prüfung selbst besteht.
EM_DASH = "\u2014"
EN_DASH = "\u2013"
MOJIBAKE_AE = "\u00c3\u00a4"
ROCKET = "\U0001F680"
SUBSTITUTE_FOR = "f" "uer"


def messages(path, text):
    return [violation.message for violation in check_rules.check_text(path, text)]


class DashTests(unittest.TestCase):
    def test_em_dash_is_rejected(self):
        self.assertTrue(messages("notes.md", f"Satz {EM_DASH} Satz"))

    def test_en_dash_is_rejected(self):
        self.assertTrue(messages("main.rs", f"// Seite 1 {EN_DASH} 3"))

    def test_hyphen_is_allowed(self):
        self.assertEqual(messages("notes.md", "Boot-Stick und USB-Laufwerk"), [])


class UmlautTests(unittest.TestCase):
    def test_mojibake_is_rejected(self):
        self.assertTrue(messages("notes.md", f"Ger{MOJIBAKE_AE}t"))

    def test_substitute_spelling_is_rejected_and_suggests_correct_word(self):
        result = messages("notes.md", f"Ein Stick {SUBSTITUTE_FOR} Windows")
        self.assertEqual(len(result), 1)
        self.assertIn("für", result[0])

    def test_substitute_spelling_is_case_insensitive(self):
        self.assertTrue(messages("notes.md", SUBSTITUTE_FOR.upper()))

    def test_correct_umlauts_are_allowed(self):
        self.assertEqual(messages("notes.md", "Größe, Prüfung, über, für"), [])

    def test_english_words_with_ue_are_allowed(self):
        self.assertEqual(messages("main.rs", "let value = queue.pop(); // true"), [])

    def test_invalid_utf8_is_rejected(self):
        text, violations = check_rules.decode("notes.md", "Gerät".encode("latin-1"))
        self.assertIsNone(text)
        self.assertEqual(len(violations), 1)

    def test_binary_files_are_skipped(self):
        text, violations = check_rules.decode("shot.png", b"\x89PNG\0\0")
        self.assertIsNone(text)
        self.assertEqual(violations, [])


class EmojiTests(unittest.TestCase):
    def test_emoji_in_markdown_is_rejected(self):
        self.assertTrue(messages("README.md", f"Schnell {ROCKET}"))

    def test_emoji_rule_only_applies_to_markdown(self):
        self.assertEqual(messages("data.json", f"\"icon\": \"{ROCKET}\""), [])


class InlineStyleTests(unittest.TestCase):
    def test_style_attribute_in_markup_is_rejected(self):
        self.assertTrue(messages("index.html", '<div style="color: red">'))

    def test_style_block_in_markup_is_rejected(self):
        self.assertTrue(messages("App.vue", "<style scoped>"))

    def test_class_attribute_is_allowed(self):
        self.assertEqual(messages("index.html", '<div class="warning">'), [])

    def test_style_assignment_in_script_is_rejected(self):
        self.assertTrue(messages("app.ts", "element.style.color = 'red';"))

    def test_style_comparison_in_script_is_allowed(self):
        self.assertEqual(messages("app.ts", "if (mode.style == other) {}"), [])

    def test_css_string_in_code_is_rejected(self):
        self.assertTrue(messages("ui.rs", "provider.load_from_" 'string("label { color: red; }");'))

    def test_css_from_file_in_code_is_allowed(self):
        self.assertEqual(messages("ui.rs", 'provider.load_from_string(include_str!("style.css"));'), [])


class DesignTokenTests(unittest.TestCase):
    def test_semantic_tokens_are_allowed(self):
        self.assertEqual(messages("app.css", ".x { color: var(--color-text); background-color: var(--color-bg); }"), [])

    def test_primitive_tokens_are_rejected(self):
        self.assertTrue(messages("app.css", ".x { color: var(--urb" "-azure-600); }"))

    def test_raw_colors_are_rejected(self):
        self.assertTrue(messages("app.css", ".x { color: #" "1f4e79; }"))
        self.assertTrue(messages("app.css", ".x { color: rgb" "(0, 0, 0); }"))

    def test_id_selectors_are_not_mistaken_for_colors(self):
        self.assertEqual(messages("app.css", "#add { color: var(--color-text); }"), [])

    def test_background_shorthand_is_rejected(self):
        self.assertTrue(messages("app.css", ".x { background: var(--color-bg); }"))

    def test_vendored_files_are_skipped(self):
        self.assertTrue(check_rules.is_vendored("app/ui/vendor/urbdesign/components.css"))
        self.assertFalse(check_rules.is_vendored("app/ui/styles/app.css"))


class CommitMessageTests(unittest.TestCase):
    def test_co_author_line_is_rejected(self):
        self.assertTrue(check_rules.check_commit_message("Fix\n\nCo-Authored-By: Someone <a@b.c>"))

    def test_ai_name_is_rejected(self):
        self.assertTrue(check_rules.check_commit_message("Mit " + "Clau" + "de erstellt"))

    def test_mentioning_project_instructions_file_is_allowed(self):
        self.assertEqual(check_rules.check_commit_message("CLAUDE.md um Release-Regeln ergänzen"), [])

    def test_git_comment_lines_are_ignored(self):
        self.assertEqual(check_rules.check_commit_message(f"Fix\n# {EM_DASH} Kommentar von git"), [])

    def test_dash_in_commit_message_is_rejected(self):
        self.assertTrue(check_rules.check_commit_message(f"Fix {EM_DASH} Details"))


if __name__ == "__main__":
    unittest.main()
