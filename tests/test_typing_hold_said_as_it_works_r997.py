"""文档中的输入延长行为不得写成绝对表述（如 never interrupt、绝不打断）。

The Rust cutover removed the Python code that this file tested. Only the check that no passage promises the wrong thing stays. The other checks read the removed page script and its numbers. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
ABSOLUTE = ("never fires mid-input", "never interrupt", "绝不打断")


def _read(rel: str) -> str:
    return (REPO / rel).read_text(encoding="utf-8")


class TestTheDocsSayWhatHappens(unittest.TestCase):
    def test_no_passage_promises_that_it_never_sends(self) -> None:
        for doc in (
            "README.md",
            "README.zh-CN.md",
            "docs/architecture.md",
            "docs/architecture.zh-CN.md",
            "docs/configuration.md",
            "docs/configuration.zh-CN.md",
        ):
            text = _read(doc)
            for claim in ABSOLUTE:
                with self.subTest(doc=doc, claim=claim):
                    self.assertNotIn(claim, text)


if __name__ == "__main__":
    unittest.main()
