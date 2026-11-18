"""测试目录与 CHANGELOG ``[Unreleased]`` 不得含相邻重复条目。

目录按整行去重；CHANGELOG 按列表项（从 ``- `` 到下一条或区段结束）去重。
发版后 ``[Unreleased]`` 只剩一条占位条目，所以不要求最少条数。
读取列表项的函数用整份 CHANGELOG 验证。
"""

from __future__ import annotations

import unittest
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
CHANGELOG = REPO_ROOT / "CHANGELOG.md"
CATALOGUES = (
    REPO_ROOT / "docs" / "contributor-guide-invariant-tests.md",
    REPO_ROOT / "docs" / "contributor-guide-invariant-tests.zh-CN.md",
)


def _unreleased_section() -> str:
    text = CHANGELOG.read_text("utf-8")
    start = text.index("## [Unreleased]")
    end = text.find("\n## [", start + len("## [Unreleased]"))
    return text[start : end if end != -1 else len(text)]


def _bullets(text: str) -> list[str]:
    bullets: list[str] = []
    current: list[str] | None = None
    for line in text.split("\n"):
        if line.startswith("- "):
            if current:
                bullets.append("\n".join(current))
            current = [line]
        elif current is not None and line.startswith("  "):
            current.append(line)
        else:
            if current:
                bullets.append("\n".join(current))
            current = None
    if current:
        bullets.append("\n".join(current))
    return bullets


def _twins(bullets: list[str]) -> list[str]:
    return [b[:80] for b, count in Counter(bullets).items() if count > 1]


class TestNothingIsWrittenTwice(unittest.TestCase):
    def test_no_catalogue_has_two_identical_rows(self) -> None:
        for path in CATALOGUES:
            rows = [
                line
                for line in path.read_text("utf-8").split("\n")
                if line.startswith("| `tests/test_")
            ]
            twins = [row[:60] for row, count in Counter(rows).items() if count > 1]
            with self.subTest(catalogue=path.name):
                self.assertGreater(len(rows), 8)
                self.assertEqual(twins, [])

    def test_no_unreleased_entry_is_written_twice(self) -> None:
        self.assertEqual(_twins(_bullets(_unreleased_section())), [])

    def test_the_reader_finds_the_bullets_of_the_changelog(self) -> None:
        # Without this check, the test above passes on a reader that finds nothing.
        self.assertGreater(len(_bullets(CHANGELOG.read_text("utf-8"))), 10)

    def test_the_check_finds_a_bullet_that_is_written_twice(self) -> None:
        section = "### Fixed\n\n- A thing\n  that runs on.\n- Other\n- A thing\n  that runs on.\n"
        self.assertEqual(_twins(_bullets(section)), ["- A thing\n  that runs on."])


if __name__ == "__main__":
    unittest.main()
