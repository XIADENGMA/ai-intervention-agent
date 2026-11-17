"""``docs/noise-levels.md`` 与 ``docs/noise-levels.zh-CN.md`` 双语 parity。

通知 / 日志 / toast 级别说明须中英结构一致。四层：文件存在且行数差 ≤30%；
``##`` 章节 1:1；H2 经 ``SECTION_MAPPING`` 映射；代码块与外链数量 parity。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DOC_EN = REPO_ROOT / "docs" / "noise-levels.md"
DOC_ZH = REPO_ROOT / "docs" / "noise-levels.zh-CN.md"

# 显式 1:1 mapping（EN 标题 → ZH-CN 标题）。
# 任一侧标题改名后需要同步更新此 mapping, layer 3 测试会拦截 unmapped。
SECTION_MAPPING: dict[str, str] = {
    "1. The 3-level × 4-channel matrix": "一、三级 × 四通道矩阵",
    "2. Level semantics": "二、级别语义",
    "3. Default rule and escalation circuit-breaker": "三、默认规则与升级熔断",
    "4. Channel semantics": "四、通道语义",
    "5. Anchor snapshot for tests": "五、测试锚点快照",
    "6. Anti-patterns": "六、反例",
    "7. Review checklist": "七、review checklist",
    "8. Automated guard": "八、自动守护",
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

    def test_at_least_8_h2_sections(self):
        en = _extract_h2_headings(DOC_EN)
        assert len(en) >= 8, (
            f"noise-levels.md should have ≥ 8 H2 sections "
            f"(current: {len(en)}). If the doc was refactored to fewer "
            f"sections, update SECTION_MAPPING and this assertion."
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

    def test_code_block_count_within_2(self):
        en_text = DOC_EN.read_text(encoding="utf-8")
        zh_text = DOC_ZH.read_text(encoding="utf-8")
        en_blocks = self._count_code_blocks(en_text)
        zh_blocks = self._count_code_blocks(zh_text)
        assert abs(en_blocks - zh_blocks) <= 2, (
            f"code block count mismatch — EN={en_blocks}, "
            f"ZH={zh_blocks}, diff > 2. Code examples should be 1:1 bilingual."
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
