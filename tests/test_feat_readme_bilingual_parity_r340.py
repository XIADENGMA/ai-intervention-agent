"""README.md 与 README.zh-CN.md 章节结构对等。

锁：``##`` 数量相等；同序章节语义对应；截图章节内图片数相等；文内 ``#anchor`` 指向本文件标题。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
README_EN = REPO_ROOT / "README.md"
README_ZH = REPO_ROOT / "README.zh-CN.md"


def _read_lines(path: Path) -> list[str]:
    return path.read_text(encoding="utf-8").splitlines()


def _extract_headings(lines: list[str], level: int) -> list[str]:
    prefix = "#" * level + " "
    return [
        line[len(prefix) :].strip()
        for line in lines
        if line.startswith(prefix) and not line.startswith("#" * (level + 1))
    ]


class TestLayer1SectionCountParity:
    def test_both_readmes_exist(self):
        assert README_EN.is_file()
        assert README_ZH.is_file()

    def test_section_count_equal(self):
        en = _extract_headings(_read_lines(README_EN), 2)
        zh = _extract_headings(_read_lines(README_ZH), 2)
        assert len(en) == len(zh), (
            f"README ## section count mismatch!\n"
            f"  EN ({len(en)}): {en}\n"
            f"  ZH ({len(zh)}): {zh}\n"
            f"NOTE: any change must audit both languages."
        )


class TestLayer2SectionIndexParity:
    """Layer 2: 第 N 个英文 section 必须对应第 N 个中文 section (语义级
    一致，不要求字面翻译)。"""

    # 章节语义 mapping（英文章节前缀 → 中文）
    # Screenshots 紧跟 Quick start；长文架构见 docs/architecture{,.zh-CN}.md
    EXPECTED_MAPPING = (
        ("Quick start", "快速开始"),
        ("Screenshots", "界面截图"),
        ("Key features", "主要特性"),
        ("Architecture overview", "架构总览"),
        ("VS Code extension", "VS Code 插件"),
        ("Configuration", "配置说明"),
        ("Documentation", "文档"),
        ("Related projects", "同类产品"),
        ("Acknowledgements", "致谢"),
        ("License", "开源协议"),
    )

    def test_section_semantic_mapping_intact(self, subtests):
        en = _extract_headings(_read_lines(README_EN), 2)
        zh = _extract_headings(_read_lines(README_ZH), 2)
        assert len(en) == len(self.EXPECTED_MAPPING), (
            f"EN README section count drift from baseline "
            f"({len(self.EXPECTED_MAPPING)}). Update EXPECTED_MAPPING."
        )
        for i, (en_prefix, zh_prefix) in enumerate(self.EXPECTED_MAPPING):
            with subtests.test(idx=i, en=en_prefix, zh=zh_prefix):
                assert en[i].startswith(en_prefix), (
                    f"EN: section {i + 1} expected to start with "
                    f"`{en_prefix}`, got `{en[i]}`"
                )
                assert zh[i].startswith(zh_prefix), (
                    f"ZH: section {i + 1} expected to start with "
                    f"`{zh_prefix}`, got `{zh[i]}`"
                )


class TestLayer3ImageAltTextParity:
    """Layer 3: 截图章节内的 ``![alt](src)`` 数量必须相等 (避免某语言
    缺截图)。"""

    @staticmethod
    def _extract_images(text: str) -> list[str]:
        # 匹配 markdown image syntax ![alt](src)
        return re.findall(r"!\[[^\]]*\]\([^)]+\)", text)

    def test_image_count_equal(self):
        en_imgs = self._extract_images(README_EN.read_text(encoding="utf-8"))
        zh_imgs = self._extract_images(README_ZH.read_text(encoding="utf-8"))
        assert len(en_imgs) == len(zh_imgs), (
            f"README image count mismatch!\n"
            f"  EN images: {len(en_imgs)}\n"
            f"  ZH images: {len(zh_imgs)}"
        )


class TestLayer4AnchorLinkIntegrity:
    """Layer 4: 任何 ``#anchor`` 链接必须能在同一文档内找到对应 heading
    (避免 dead anchors)。"""

    @staticmethod
    def _extract_anchor_links(text: str) -> set[str]:
        """提取 markdown link `(#anchor)`（排除外部 URL）。"""
        return set(re.findall(r"\]\(#([a-z0-9\-]+)\)", text, re.IGNORECASE))

    @staticmethod
    def _heading_to_anchor(heading: str) -> str:
        """Markdown heading → anchor slug (GitHub style)."""
        # 简化：转小写，空格 → "-", 移除非字母数字字符
        s = heading.lower()
        s = re.sub(r"[^\w\s-]", "", s)
        s = re.sub(r"\s+", "-", s.strip())
        return s

    def test_en_anchors_resolve(self):
        text = README_EN.read_text(encoding="utf-8")
        anchors = self._extract_anchor_links(text)
        if not anchors:
            return  # nothing to check
        # 提取所有 heading anchors (level 1-4)
        all_headings: list[str] = []
        for level in range(1, 5):
            all_headings.extend(_extract_headings(_read_lines(README_EN), level))
        valid_slugs = {self._heading_to_anchor(h) for h in all_headings}
        unresolved = anchors - valid_slugs
        assert not unresolved, (
            f"EN: dead anchor links!\n"
            f"  unresolved: {sorted(unresolved)}\n"
            f"  available slugs (sample): {sorted(valid_slugs)[:10]}..."
        )
