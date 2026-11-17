"""扩展 ``CHANGELOG.md`` 应说明 1.8.9 之后去哪里看完整记录。

Open VSX 的 Changelog 来自 ``packages/vscode/CHANGELOG.md``，末条停在 1.8.9，``[Unreleased]``
曾为空；1.9.1 之后的扩展改动写在根 ``CHANGELOG.md``。``[Unreleased]`` 现有一句指向根文件。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
EXTENSION_CHANGELOG = REPO_ROOT / "packages" / "vscode" / "CHANGELOG.md"
ROOT_CHANGELOG = REPO_ROOT / "CHANGELOG.md"


def _versions(text: str) -> list[tuple[int, ...]]:
    return [
        tuple(int(p) for p in m.group(1).split("."))
        for m in re.finditer(r"^## \[(\d+\.\d+\.\d+)\]", text, re.M)
    ]


class TestTheExtensionChangelogPointsOn(unittest.TestCase):
    def test_unreleased_says_where_the_later_releases_are(self) -> None:
        text = EXTENSION_CHANGELOG.read_text("utf-8")
        start = text.index("## [Unreleased]")
        note = text[start : text.index("\n## [", start + 5)]
        newest = max(_versions(text))
        self.assertIn("[root `CHANGELOG.md`][root-changelog]", note)
        self.assertIn(".".join(map(str, newest)), note)
        self.assertIn("[root-changelog]: https://github.com/", text)

    def test_the_root_changelog_has_the_releases_after_it(self) -> None:
        newest_here = max(_versions(EXTENSION_CHANGELOG.read_text("utf-8")))
        later = [
            v for v in _versions(ROOT_CHANGELOG.read_text("utf-8")) if v > newest_here
        ]
        self.assertTrue(later)


if __name__ == "__main__":
    unittest.main()
