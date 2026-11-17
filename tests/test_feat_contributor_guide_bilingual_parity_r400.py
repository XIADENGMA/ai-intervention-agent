"""``docs/contributor-guide-invariant-tests.{md,zh-CN.md}`` 双语 parity 护栏。

方法学入口文档中英文必须同步，否则贡献者按不同版本写 invariant 或 README 链到过期 zh-CN。

四层检查：

1. 两文件存在，行数相差 ≤ 30%
2. ``##`` 章节数量与顺序 1:1
3. 每个英文 H2 在 ``SECTION_MAPPING`` 中有中文映射
4. 代码块（triple-backtick fence）数量接近平衡
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DOC_EN = REPO_ROOT / "docs" / "contributor-guide-invariant-tests.md"
DOC_ZH = REPO_ROOT / "docs" / "contributor-guide-invariant-tests.zh-CN.md"

SECTION_MAPPING: dict[str, str] = {
    "1. What is an invariant test?": "1. 什么是不变量测试",
    "2. When to write one": "2. 何时该写",
    "3. Five recurring patterns": "3. 五种常见模式",
    "4. Anti-patterns to avoid": "4. 应该回避的反模式",
    "5. Workflow": "5. 工作流",
    "6. Invariant test map": "6. 不变量测试地图",
    "7. Further reading": "7. 进一步阅读",
}


def _extract_h2_headings(path: Path) -> list[str]:
    text = path.read_text(encoding="utf-8")
    out: list[str] = []
    for line in text.splitlines():
        if line.startswith("## ") and not line.startswith("### "):
            out.append(line[3:].strip())
    return out


class TestLayer1AnchorAndLineBalance:
    """Layer 1: 文件存在 + 行数差异 ≤ 30%。"""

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
            f"(EN={len(en_lines)}, ZH={len(zh_lines)}); ≤ 30% expected"
        )


class TestLayer2StructuralParity:
    """Layer 2: ## 章节数量 + 顺序 1:1 映射。"""

    def test_h2_count_equal(self):
        en = _extract_h2_headings(DOC_EN)
        zh = _extract_h2_headings(DOC_ZH)
        assert len(en) == len(zh), (
            f"H2 count mismatch — EN has {len(en)} sections, "
            f"ZH has {len(zh)}. EN={en}, ZH={zh}"
        )


class TestLayer3SemanticMapping:
    """Layer 3: 每个 H2 必须在 SECTION_MAPPING 内有 1:1 mapping。"""

    def test_every_en_section_in_mapping(self):
        en = _extract_h2_headings(DOC_EN)
        missing = [s for s in en if s not in SECTION_MAPPING]
        assert not missing, (
            f"EN H2 missing from SECTION_MAPPING: "
            f"{missing}. Update SECTION_MAPPING or rename headings."
        )

    def test_every_zh_section_in_mapping(self):
        zh = _extract_h2_headings(DOC_ZH)
        zh_values = set(SECTION_MAPPING.values())
        missing = [s for s in zh if s not in zh_values]
        assert not missing, f"ZH H2 missing from SECTION_MAPPING values: {missing}"

    def test_order_matches_via_mapping(self):
        en = _extract_h2_headings(DOC_EN)
        zh = _extract_h2_headings(DOC_ZH)
        expected_zh = [SECTION_MAPPING.get(e, "<UNMAPPED>") for e in en]
        assert zh == expected_zh, (
            f"H2 order mismatch.\nEN -> mapped: {expected_zh}\nZH actual: {zh}"
        )


class TestLayer4ContentArtifactsParity:
    """Layer 4: 代码块计数 + 外链计数 parity。"""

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

    def test_external_link_count_within_3(self):
        en_text = DOC_EN.read_text(encoding="utf-8")
        zh_text = DOC_ZH.read_text(encoding="utf-8")
        en_links = self._count_external_links(en_text)
        zh_links = self._count_external_links(zh_text)
        assert abs(en_links - zh_links) <= 3, (
            f"external link count differs by "
            f"{abs(en_links - zh_links)} (EN={en_links}, "
            f"ZH={zh_links}); ≤ 3 expected"
        )
