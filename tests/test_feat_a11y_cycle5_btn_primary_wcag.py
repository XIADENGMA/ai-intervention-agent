"""``.btn-primary`` 默认与 hover 态：白字与背景对比度须达 WCAG 2.1 AA-normal (4.5:1)。

暗色与亮色主题各测 default/hover。``:active`` 仍允许 Anthropic Orange 品牌色字面量。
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


def _parse_hex(hex_str: str) -> tuple[int, int, int]:
    h = hex_str.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


def _relative_luminance(rgb: tuple[int, int, int]) -> float:
    def _conv(c: int) -> float:
        c_norm = c / 255
        return (
            c_norm / 12.92 if c_norm <= 0.03928 else ((c_norm + 0.055) / 1.055) ** 2.4
        )

    return 0.2126 * _conv(rgb[0]) + 0.7152 * _conv(rgb[1]) + 0.0722 * _conv(rgb[2])


def _contrast(c1: str, c2: str) -> float:
    l1 = _relative_luminance(_parse_hex(c1))
    l2 = _relative_luminance(_parse_hex(c2))
    if l1 < l2:
        l1, l2 = l2, l1
    return (l1 + 0.05) / (l2 + 0.05)


def _extract_bg_from_rule(css: str, selector_regex: str) -> str | None:
    """从匹配 selector 的规则块中取第一个 ``background:`` hex 值。"""
    rule_pat = re.compile(
        selector_regex + r"[^{]*\{([^{}]*)\}",
        re.MULTILINE,
    )
    bg_pat = re.compile(r"background\s*:\s*(#[0-9a-fA-F]{6})", re.IGNORECASE)
    for block_match in rule_pat.finditer(css):
        body = block_match.group(1)
        bg_match = bg_pat.search(body)
        if bg_match:
            return bg_match.group(1).lower()
    return None


AA_NORMAL = 4.5
WHITE = "#ffffff"


class TestBtnPrimaryDarkContrast(unittest.TestCase):
    """暗色主题 ``.btn-primary`` 与白色文字对比度 ≥ 4.5:1。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_default_white_on_bg(self) -> None:
        # 必须用 negative lookahead (?!:) 排除 :hover/:active 等 pseudo
        bg = _extract_bg_from_rule(self.css, r"^\.btn-primary(?!:|-)")
        assert bg is not None, "找不到 .btn-primary 默认规则 (排除 :hover/-foo)"
        contrast = _contrast(WHITE, bg)
        self.assertGreaterEqual(
            contrast,
            AA_NORMAL,
            f"dark .btn-primary 默认 white-on-{bg} contrast = {contrast:.2f}:1 "
            f"< {AA_NORMAL}（须满足 AA-normal）",
        )

    def test_hover_white_on_bg(self) -> None:
        bg = _extract_bg_from_rule(self.css, r"^\.btn-primary:hover(?!:|-)")
        assert bg is not None, "找不到 .btn-primary:hover 规则"
        contrast = _contrast(WHITE, bg)
        self.assertGreaterEqual(
            contrast,
            AA_NORMAL,
            f"dark .btn-primary:hover white-on-{bg} = {contrast:.2f}:1 < {AA_NORMAL}",
        )


class TestBtnPrimaryLightContrast(unittest.TestCase):
    """亮色主题 ``.btn-primary`` 与白色文字对比度 ≥ 4.5:1。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_default_white_on_bg(self) -> None:
        bg = _extract_bg_from_rule(
            self.css, r"\[data-theme=\"light\"\]\s+\.btn-primary(?!:|-|\s+span)"
        )
        assert bg is not None, "找不到 [data-theme=light] .btn-primary 默认规则"
        contrast = _contrast(WHITE, bg)
        self.assertGreaterEqual(
            contrast,
            AA_NORMAL,
            f"light .btn-primary 默认 white-on-{bg} = {contrast:.2f}:1 < "
            f"{AA_NORMAL}（须满足 AA-normal）。"
            f"建议色：#b35730 (4.86:1)。",
        )

    def test_hover_white_on_bg(self) -> None:
        bg = _extract_bg_from_rule(
            self.css, r"\[data-theme=\"light\"\]\s+\.btn-primary:hover(?!:|-)"
        )
        assert bg is not None, "找不到 [data-theme=light] .btn-primary:hover 规则"
        contrast = _contrast(WHITE, bg)
        self.assertGreaterEqual(
            contrast,
            AA_NORMAL,
            f"light .btn-primary:hover white-on-{bg} = {contrast:.2f}:1 < {AA_NORMAL}",
        )


class TestActiveStillUsesBrandOrange(unittest.TestCase):
    """``.btn-primary:active`` 仍须包含 Anthropic Orange 相关 hex。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_btn_active_block_contains_orange_hex(self) -> None:
        # 取 [data-theme=light] .btn(-primary|-secondary)?:active 规则块
        block_pat = re.compile(
            r"\[data-theme=\"light\"\][^{]*\.btn(?:-(?:primary|secondary))?:active[^{]*\{([^}]+)\}",
            re.DOTALL,
        )
        m = block_pat.search(self.css)
        self.assertIsNotNone(m, ".btn:active 规则块丢失？")
        assert m is not None
        body = m.group(1)
        self.assertTrue(
            re.search(r"#(?:d97757|c56a4c)", body, re.IGNORECASE)
            or re.search(r"rgba\(\s*217\s*,\s*119\s*,\s*87", body, re.IGNORECASE),
            "active 规则块不再含 Anthropic Orange (#d97757/#c56a4c/RGB)。"
            "只应改 default 与 :hover，须保留 :active。",
        )


if __name__ == "__main__":
    unittest.main()
