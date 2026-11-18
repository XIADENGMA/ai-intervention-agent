"""The invariant-test contributor guide catalogue must reference real tests.

`docs/contributor-guide-invariant-tests{,.zh-CN}.md` §6 lists repository-wide invariant tests.
This module locks:

1. Both guide files exist.
2. EN §6 paths are ``tests/test_*.py`` files that exist on disk.
3. zh-CN §6 lists the same test paths as EN.
4. Each cited file is parseable Python.
5. The guides cross-link EN ↔ zh-CN.
6. §6 tables are non-empty.
"""

from __future__ import annotations

import ast
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
GUIDE_EN = REPO_ROOT / "docs" / "contributor-guide-invariant-tests.md"
GUIDE_ZH = REPO_ROOT / "docs" / "contributor-guide-invariant-tests.zh-CN.md"

# Markdown table-cell regex for matching a backtick-wrapped relative
# test path like ``tests/test_foo_invariant_rNNN.py``.
_TEST_PATH_RE = re.compile(r"`(tests/test_[A-Za-z0-9_]+\.py)`")


def _extract_test_paths(markdown: str) -> set[str]:
    return set(_TEST_PATH_RE.findall(markdown))


class TestGuideFilesExist(unittest.TestCase):
    def test_en_guide_exists(self) -> None:
        self.assertTrue(
            GUIDE_EN.is_file(),
            f"guide file missing: {GUIDE_EN}",
        )

    def test_zh_guide_exists(self) -> None:
        self.assertTrue(
            GUIDE_ZH.is_file(),
            f"zh-CN guide file missing: {GUIDE_ZH}",
        )


class TestCataloguesAreNonEmpty(unittest.TestCase):
    def test_en_catalogue_lists_at_least_eight_tests(self) -> None:
        paths = _extract_test_paths(GUIDE_EN.read_text(encoding="utf-8"))
        self.assertGreaterEqual(
            len(paths),
            8,
            (
                "EN guide §6 catalogue references "
                f"{len(paths)} test files; expected at least 8 "
                "(dropping below 8 likely means the catalogue section "
                "was accidentally truncated)."
            ),
        )

    def test_zh_catalogue_lists_at_least_eight_tests(self) -> None:
        paths = _extract_test_paths(GUIDE_ZH.read_text(encoding="utf-8"))
        self.assertGreaterEqual(len(paths), 8)


class TestCatalogueEntriesPointAtRealFiles(unittest.TestCase):
    def test_every_en_referenced_test_file_exists(self) -> None:
        paths = _extract_test_paths(GUIDE_EN.read_text(encoding="utf-8"))
        missing = sorted(p for p in paths if not (REPO_ROOT / p).is_file())
        self.assertEqual(
            missing,
            [],
            (
                "EN guide §6 catalogue references test files that "
                f"don't exist on disk: {missing}. Either a test was "
                "renamed/deleted without updating the guide, or the "
                "guide has a typo'd path."
            ),
        )

    def test_every_zh_referenced_test_file_exists(self) -> None:
        paths = _extract_test_paths(GUIDE_ZH.read_text(encoding="utf-8"))
        missing = sorted(p for p in paths if not (REPO_ROOT / p).is_file())
        self.assertEqual(missing, [])

    def test_every_referenced_test_file_is_valid_python(self) -> None:
        # Combine both guides' references. If either guide passes
        # but the file cannot be parsed, fail loudly.
        en_paths = _extract_test_paths(GUIDE_EN.read_text(encoding="utf-8"))
        zh_paths = _extract_test_paths(GUIDE_ZH.read_text(encoding="utf-8"))
        all_paths = sorted(en_paths | zh_paths)
        for path in all_paths:
            full = REPO_ROOT / path
            if not full.is_file():
                continue  # caught by the file-existence tests above
            with self.subTest(path=path):
                try:
                    ast.parse(full.read_text(encoding="utf-8"))
                except SyntaxError as exc:
                    self.fail(
                        f"{path} referenced by the invariant-test "
                        f"guide catalogue but contains a SyntaxError: {exc}"
                    )


class TestBilingualCatalogueParity(unittest.TestCase):
    def test_en_and_zh_catalogues_reference_the_same_files(self) -> None:
        en_paths = _extract_test_paths(GUIDE_EN.read_text(encoding="utf-8"))
        zh_paths = _extract_test_paths(GUIDE_ZH.read_text(encoding="utf-8"))
        only_in_en = sorted(en_paths - zh_paths)
        only_in_zh = sorted(zh_paths - en_paths)
        self.assertEqual(
            (only_in_en, only_in_zh),
            ([], []),
            (
                "Bilingual catalogue desync. Files only referenced "
                f"in EN: {only_in_en}. Files only referenced in "
                f"zh-CN: {only_in_zh}. Catalogue rows are *data* "
                "(unlike prose); when adding a row, add it to BOTH "
                "guides simultaneously."
            ),
        )


class TestGuidesCrossLink(unittest.TestCase):
    def test_en_guide_links_to_zh_guide(self) -> None:
        self.assertIn(
            "contributor-guide-invariant-tests.zh-CN.md",
            GUIDE_EN.read_text(encoding="utf-8"),
            "EN guide does not link to its zh-CN sibling.",
        )

    def test_zh_guide_links_to_en_guide(self) -> None:
        self.assertIn(
            "contributor-guide-invariant-tests.md",
            GUIDE_ZH.read_text(encoding="utf-8"),
            "zh-CN guide does not link to its EN sibling.",
        )


# One catalogue row per table line.
#
# A missing newline once glued two rows into one wide row; path-only checks did not catch it.
# A row starts with a backtick-wrapped ``tests/test_….py`` path in the first column.
_ROW_OPENER_RE = re.compile(r"\|[ \t]*`tests/test_[A-Za-z0-9_]+\.py`[ \t]*\|")


def _lines_holding_more_than_one_row(guide: Path) -> list[int]:
    lines = guide.read_text(encoding="utf-8").split("\n")
    return [
        number
        for number, line in enumerate(lines, start=1)
        if len(_ROW_OPENER_RE.findall(line)) > 1
    ]


class TestEveryCatalogueRowHasItsOwnLine(unittest.TestCase):
    def test_en_guide_has_no_two_rows_on_one_line(self) -> None:
        self.assertEqual(
            _lines_holding_more_than_one_row(GUIDE_EN),
            [],
            "EN guide: a catalogue row was appended to the end of the previous row's line "
            "(a missing newline); the table then shows one wide row instead of two.",
        )

    def test_zh_guide_has_no_two_rows_on_one_line(self) -> None:
        self.assertEqual(
            _lines_holding_more_than_one_row(GUIDE_ZH),
            [],
            "zh-CN guide: a catalogue row was appended to the end of the previous row's line "
            "(a missing newline); the table then shows one wide row instead of two.",
        )

    def test_the_check_sees_two_rows_on_one_line(self) -> None:
        # Control: flag two row openers on one line; stay quiet when rows are on separate lines.
        row_a = "| `tests/test_a_r905.py` | text of a. |"
        row_b = "| `tests/test_b_r906.py` | text of b. |"
        glued = row_a + row_b[1:]
        self.assertEqual(len(_ROW_OPENER_RE.findall(glued)), 2)
        self.assertEqual(len(_ROW_OPENER_RE.findall(row_a)), 1)
        self.assertEqual(len(_ROW_OPENER_RE.findall(row_b)), 1)
        self.assertEqual(
            [
                len(_ROW_OPENER_RE.findall(line))
                for line in (row_a + "\n" + row_b).split("\n")
            ],
            [1, 1],
        )


if __name__ == "__main__":
    unittest.main()
