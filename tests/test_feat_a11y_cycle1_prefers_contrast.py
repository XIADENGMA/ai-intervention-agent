"""``prefers-contrast: more`` 时 focus indicator 加强回归测试。

用户开启系统高对比时，``main.css`` 在 ``@layer a11y`` 内的
``@media (prefers-contrast: more)`` 须把 ``:focus-visible`` 的 outline 调到
4px 宽、3px offset，``outline-color: Highlight``。常规模式仍用 2px 品牌色。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

CSS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "css"
    / "main.css"
)


class TestPrefersContrastMore(unittest.TestCase):
    """``prefers-contrast: more`` focus indicator upgrade in main.css."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_media_query_block_exists(self) -> None:
        self.assertIn(
            "@media (prefers-contrast: more)",
            self.css,
            "main.css 必须含 @media (prefers-contrast: more) block",
        )

    def test_media_query_inside_a11y_layer(self) -> None:
        # 从 @media (prefers-contrast: more) 往前找最近的 @layer a11y
        media_idx = self.css.find("@media (prefers-contrast: more)")
        self.assertGreater(media_idx, -1)
        preceding = self.css[:media_idx]
        last_layer_idx = preceding.rfind("@layer ")
        self.assertGreater(
            last_layer_idx,
            -1,
            "prefers-contrast 块必须出现在某个 @layer 块内",
        )
        layer_line = self.css[last_layer_idx : last_layer_idx + 50]
        self.assertIn(
            "@layer a11y",
            layer_line,
            "prefers-contrast 块必须 in @layer a11y（保证不被普通组件 "
            "CSS 覆盖；@layer 优先级顺序由 CSS 标准保证）",
        )

    def test_outline_width_thicker(self) -> None:
        block = self._extract_media_block()
        self.assertIn(
            "outline-width: 4px",
            block,
            "prefers-contrast: more 必须把 outline 加粗到 4px"
            "（常规 2px 在 High Contrast 模式下可能看不清）",
        )

    def test_outline_offset_increased(self) -> None:
        block = self._extract_media_block()
        self.assertIn(
            "outline-offset: 3px",
            block,
            "prefers-contrast: more 必须增大 outline-offset 到 3px"
            "（离元素更远 = 与背景对比更强）",
        )

    def test_outline_color_uses_system_highlight(self) -> None:
        block = self._extract_media_block()
        self.assertIn(
            "outline-color: Highlight",
            block,
            "prefers-contrast: more 必须用系统 Highlight 色，复用用户"
            "已选高对比方案，避免品牌色与之冲突",
        )

    def test_media_query_targets_focus_visible(self) -> None:
        block = self._extract_media_block()
        self.assertIn(
            ":focus-visible",
            block,
            "prefers-contrast 升级必须针对 :focus-visible，不影响 "
            "鼠标点击焦点（与现有 a11y 焦点策略一致）",
        )

    def test_r256_media_block_present(self) -> None:
        """``@media (prefers-contrast: more)`` block must exist."""
        media_idx = self.css.find("@media (prefers-contrast: more)")
        self.assertGreater(media_idx, -1)

    def _extract_media_block(self) -> str:
        """Extract the ``@media (prefers-contrast: more)`` rule body."""
        match = re.search(
            r"@media \(prefers-contrast: more\)\s*\{(.*?)\n\s*\}\s*\n\s*\}",
            self.css,
            re.DOTALL,
        )
        # Regex targets nested @layer { @media { ... } }; else brace-count fallback
        if match:
            return match.group(1)
        # fallback brace counting
        start = self.css.find("@media (prefers-contrast: more)")
        assert start != -1
        open_idx = self.css.find("{", start)
        depth = 0
        for i in range(open_idx, len(self.css)):
            ch = self.css[i]
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    return self.css[open_idx + 1 : i]
        raise AssertionError("无法解析 @media (prefers-contrast: more) block")


if __name__ == "__main__":
    unittest.main()
