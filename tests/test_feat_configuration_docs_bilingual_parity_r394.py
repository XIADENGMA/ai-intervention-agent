"""``docs/configuration.md`` 与 ``configuration.zh-CN.md`` 双语结构一致。

四层：两文件存在且行数差 ≤30%；``##`` 章节数量与顺序 1:1；``SECTION_MAPPING`` 锁定章节中英对应；围栏代码块数量一致。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DOC_EN = REPO_ROOT / "docs" / "configuration.md"
DOC_ZH = REPO_ROOT / "docs" / "configuration.zh-CN.md"

SECTION_MAPPING: dict[str, str] = {
    "Configuration": "配置文件说明",
    "Backward compatibility": "向后兼容",
    "Sections": "配置段说明",
    "Minimal example": "最小示例",
    # README 结构重构时从首页迁入的 iPhone 快捷指令 + Bark 教程
    "Recommended iPhone setup: Shortcuts + Bark": "iPhone 推荐用法：快捷指令 + Bark",
}


def _extract_h2_headings(path: Path) -> list[str]:
    text = path.read_text(encoding="utf-8")
    out: list[str] = []
    for line in text.splitlines():
        if line.startswith("## ") and not line.startswith("### "):
            out.append(line[3:].strip())
    return out


class TestLayer1AnchorAndLineBalance:
    """两文件存在，行数差 ≤30%。"""

    def test_en_file_exists(self):
        assert DOC_EN.is_file(), f"{DOC_EN} missing"

    def test_zh_file_exists(self):
        assert DOC_ZH.is_file(), f"{DOC_ZH} missing"

    def test_line_count_within_30_percent(self):
        en_lines = DOC_EN.read_text(encoding="utf-8").splitlines()
        zh_lines = DOC_ZH.read_text(encoding="utf-8").splitlines()
        ratio = abs(len(en_lines) - len(zh_lines)) / max(len(en_lines), len(zh_lines))
        assert ratio <= 0.30, (
            f"line count differs by {ratio:.1%} "
            f"(EN={len(en_lines)}, ZH={len(zh_lines)}); ≤ 30% expected "
            f"for true bilingual parity"
        )


class TestLayer2StructuralParity:
    """``##`` 章节数量与顺序一一对应。"""

    def test_h2_count_equal(self):
        en = _extract_h2_headings(DOC_EN)
        zh = _extract_h2_headings(DOC_ZH)
        assert len(en) == len(zh), (
            f"H2 count mismatch — EN has {len(en)} sections, "
            f"ZH has {len(zh)}. EN={en}, ZH={zh}"
        )


class TestLayer3SemanticMapping:
    """英文章节标题均在 ``SECTION_MAPPING`` 中有中文对应。"""

    def test_every_en_section_in_mapping(self):
        en = _extract_h2_headings(DOC_EN)
        missing = [s for s in en if s not in SECTION_MAPPING]
        assert not missing, (
            f"EN H2 sections missing from SECTION_MAPPING: "
            f"{missing}. Update SECTION_MAPPING or rename headings."
        )

    def test_every_zh_section_in_mapping(self):
        zh = _extract_h2_headings(DOC_ZH)
        zh_values = set(SECTION_MAPPING.values())
        missing = [s for s in zh if s not in zh_values]
        assert not missing, (
            f"ZH H2 sections missing from SECTION_MAPPING values: {missing}"
        )

    def test_order_matches_via_mapping(self):
        en = _extract_h2_headings(DOC_EN)
        zh = _extract_h2_headings(DOC_ZH)
        expected_zh = [SECTION_MAPPING.get(e, "<UNMAPPED>") for e in en]
        assert zh == expected_zh, (
            f"H2 order mismatch.\nEN -> mapped: {expected_zh}\nZH actual: {zh}"
        )


class TestLayer4ContentArtifactsParity:
    """中英文围栏代码块数量相同。"""

    @staticmethod
    def _count_code_blocks(text: str) -> int:
        return text.count("```") // 2

    @staticmethod
    def _count_external_links(text: str) -> int:
        return len(re.findall(r"\]\(https?://", text))

    def test_code_block_count_equal(self):
        en_text = DOC_EN.read_text(encoding="utf-8")
        zh_text = DOC_ZH.read_text(encoding="utf-8")
        en_blocks = self._count_code_blocks(en_text)
        zh_blocks = self._count_code_blocks(zh_text)
        assert en_blocks == zh_blocks, (
            f"code block count mismatch — EN={en_blocks}, "
            f"ZH={zh_blocks}. Code examples should be 1:1 bilingual."
        )

    def test_external_link_count_within_2(self):
        en_text = DOC_EN.read_text(encoding="utf-8")
        zh_text = DOC_ZH.read_text(encoding="utf-8")
        en_links = self._count_external_links(en_text)
        zh_links = self._count_external_links(zh_text)
        assert abs(en_links - zh_links) <= 2, (
            f"external link count differs by "
            f"{abs(en_links - zh_links)} (EN={en_links}, "
            f"ZH={zh_links}); ≤ 2 expected"
        )
