"""``docs/troubleshooting.md`` 与 ``docs/troubleshooting.zh-CN.md`` 结构对齐。

检查 ``##`` / ``###`` 数量与编号章节顺序是否一致。不检查译文质量。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DOC_EN = REPO_ROOT / "docs" / "troubleshooting.md"
DOC_ZH = REPO_ROOT / "docs" / "troubleshooting.zh-CN.md"


def _read_lines(path: Path) -> list[str]:
    return path.read_text(encoding="utf-8").splitlines()


def _extract_headings(lines: list[str], level: int) -> list[str]:
    """提取指定 ``##`` 级别的 heading 文本（不含 ``#`` 前缀）。"""
    prefix = "#" * level + " "
    return [
        line[len(prefix) :].strip()
        for line in lines
        if line.startswith(prefix) and not line.startswith("#" * (level + 1))
    ]


class TestLayer1SectionCountParity:
    """Layer 1: ``##`` 级章节数量必须严格相等。"""

    def test_both_docs_exist(self):
        assert DOC_EN.is_file(), f"{DOC_EN} missing"
        assert DOC_ZH.is_file(), f"{DOC_ZH} missing"

    def test_section_count_equal(self):
        en = _extract_headings(_read_lines(DOC_EN), 2)
        zh = _extract_headings(_read_lines(DOC_ZH), 2)
        assert len(en) == len(zh), (
            f"## section count mismatch!\n"
            f"  EN ({len(en)}): {en}\n"
            f"  ZH ({len(zh)}): {zh}\n"
            f"diff: EN-only={set(en) - set(zh)}, ZH-only={set(zh) - set(en)}"
        )


class TestLayer2SubsectionCountParity:
    """Layer 2: ``###`` 级子章节数量必须严格相等。"""

    def test_subsection_count_equal(self):
        en = _extract_headings(_read_lines(DOC_EN), 3)
        zh = _extract_headings(_read_lines(DOC_ZH), 3)
        assert len(en) == len(zh), (
            f"### subsection count mismatch!\n"
            f"  EN ({len(en)}): {en}\n"
            f"  ZH ({len(zh)}): {zh}"
        )


class TestLayer3NumberedSectionIndexParity:
    """Layer 3: ``## 1.``, ``## 2.`` 等编号章节必须英中文都有，编号顺序
    一致。"""

    @staticmethod
    def _extract_numbered_indices(headings: list[str]) -> list[int]:
        """提取章节编号（例如 "1. Web UI does not start" → 1）。"""
        indices: list[int] = []
        for h in headings:
            m = re.match(r"(\d+)\.\s+", h)
            if m:
                indices.append(int(m.group(1)))
        return indices

    def test_numbered_indices_match(self):
        en_h = _extract_headings(_read_lines(DOC_EN), 2)
        zh_h = _extract_headings(_read_lines(DOC_ZH), 2)
        en_nums = self._extract_numbered_indices(en_h)
        zh_nums = self._extract_numbered_indices(zh_h)
        assert en_nums == zh_nums, (
            f"numbered section indices differ!\n  EN: {en_nums}\n  ZH: {zh_nums}"
        )

    def test_indices_are_sequential_from_1(self):
        """编号必须从 1 开始连续，没有跳号。"""
        en_h = _extract_headings(_read_lines(DOC_EN), 2)
        en_nums = self._extract_numbered_indices(en_h)
        if en_nums:
            expected = list(range(1, len(en_nums) + 1))
            assert en_nums == expected, (
                f"EN numbered sections must be 1..N sequential, "
                f"got {en_nums} (expected {expected})"
            )
