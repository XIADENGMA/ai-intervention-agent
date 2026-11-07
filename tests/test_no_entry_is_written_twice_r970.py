"""R970 回归护栏：测试目录和 CHANGELOG 的 [Unreleased] 区段里，没有写了两遍的条目。

R969 的说明在 ``CHANGELOG.md`` 和两份测试目录里各被插入了两次（同一段文字紧挨着出现两遍），
门禁照样通过：没有任何检查看重复。目录本来就允许同一个 R 编号对应多个测试模块，所以这里比的是
整行；CHANGELOG 比的是整条（一条从 ``- `` 开始，到下一条或区段结束为止）。
"""

from __future__ import annotations

import unittest
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
CATALOGUES = (
    REPO_ROOT / "docs" / "contributor-guide-invariant-tests.md",
    REPO_ROOT / "docs" / "contributor-guide-invariant-tests.zh-CN.md",
)


def _unreleased_bullets() -> list[str]:
    text = (REPO_ROOT / "CHANGELOG.md").read_text("utf-8")
    start = text.index("## [Unreleased]")
    end = text.find("\n## [", start + len("## [Unreleased]"))
    bullets: list[str] = []
    current: list[str] | None = None
    for line in text[start : end if end != -1 else len(text)].split("\n"):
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


class TestNothingIsWrittenTwice(unittest.TestCase):
    def test_no_catalogue_has_two_identical_rows(self) -> None:
        for path in CATALOGUES:
            rows = [
                line
                for line in path.read_text("utf-8").split("\n")
                if line.startswith("| R")
            ]
            twins = [row[:60] for row, count in Counter(rows).items() if count > 1]
            with self.subTest(catalogue=path.name):
                self.assertGreater(len(rows), 100)
                self.assertEqual(twins, [])

    def test_no_unreleased_entry_is_written_twice(self) -> None:
        bullets = _unreleased_bullets()
        twins = [b[:80] for b, count in Counter(bullets).items() if count > 1]
        self.assertGreater(len(bullets), 10)
        self.assertEqual(twins, [])


if __name__ == "__main__":
    unittest.main()
