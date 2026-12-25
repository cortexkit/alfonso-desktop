#!/usr/bin/env python3
"""Test the rules of check-components.py without reading any crate."""

import runpy
import unittest
from pathlib import Path

CHECK = runpy.run_path(str(Path(__file__).with_name("check-components.py")))
FILES = CHECK["FILES"]
# One file for each pattern, and an entry for each name the patterns give.
CARRIED = [pattern.replace("*", "x") for pattern in FILES]
LISTED = {name for name in FILES.values() if name}


class Components(unittest.TestCase):
    def problems(self, files=CARRIED, entries=LISTED):
        return CHECK["problems"](files, set(files), entries)

    def test_every_file_with_its_entry_passes(self):
        self.assertEqual(self.problems(), [])

    def test_a_font_nobody_listed_fails(self):
        font = "rune 0.0.1/assets/Geist-Regular.ttf"
        found = self.problems(files=CARRIED + [font])
        self.assertEqual(len(found), 1)
        self.assertTrue(found[0].startswith(font + " is new, and nothing says what it is."), found)

    def test_an_icon_folder_nobody_listed_fails(self):
        icon = "./assets/new-icons/star.svg"
        found = self.problems(files=CARRIED + [icon])
        self.assertEqual(len(found), 1)
        self.assertTrue(found[0].startswith(icon + " is new, and nothing says what it is."), found)

    def test_a_listed_file_that_is_gone_fails(self):
        icons = "./assets/lucide/icons.tsv"
        found = self.problems(files=[path for path in CARRIED if path != icons])
        self.assertEqual(len(found), 1)
        self.assertTrue(found[0].startswith(icons + " is gone."), found)
        self.assertIn('when no other line names "Lucide icons", its entry', found[0])

    def test_an_updated_crate_says_which_entry_to_look_at_and_which_line_to_change(self):
        fonts = "hayro-font 0.6.0/assets/*.pfb"
        found = self.problems(files=[path.replace("hayro-font 0.6.0", "hayro-font 0.7.0") for path in CARRIED])
        self.assertEqual(len(found), 1, "the updated crate's files are not reported as new as well")
        lines = Path(CHECK["__file__"]).read_text(encoding="utf-8").splitlines()
        line = 1 + next(at for at, text in enumerate(lines) if fonts in text)
        self.assertTrue(found[0].startswith("hayro-font was 0.6.0 and is now 0.7.0. Look at the entry "
                                            '"PDFium standard fonts (Foxit)" in licenses/components.json.'), found)
        self.assertTrue(found[0].endswith(
            f"change 0.6.0 to the new version on line {line} of script/release/check-components.py."), found)

    def test_a_missing_entry_fails(self):
        for name in ("Lucide icons", "Cantarell", "Inter", "KDE Plasma blur protocol"):
            with self.subTest(name=name):
                found = self.problems(entries=LISTED - {name})
                self.assertEqual(len(found), 1)
                self.assertTrue(found[0].startswith(f'licenses/components.json has no entry named "{name}"'), found)


if __name__ == "__main__":
    unittest.main()
