"""浅色模式下 seven 个高频组件不得再漏 iOS 蓝 (0,122,255)。

``[data-theme=light]`` override 使用 Anthropic Orange；深色默认规则不变。
解析 ``main.css`` 用选择器正则 + RGB 三元组断言。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
CSS_FILE = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"

_THEME_LIGHT_PREFIX = r"\[data-theme=['\"]light['\"]\]"
_ORANGE_RGB = r"rgba?\s*\(\s*217\s*,\s*119\s*,\s*87"
_IOS_BLUE_RGB = r"rgba?\s*\(\s*0\s*,\s*122\s*,\s*255"


def _read_css() -> str:
    if not CSS_FILE.exists():
        raise FileNotFoundError(f"main.css 不存在：{CSS_FILE}")
    return CSS_FILE.read_text(encoding="utf-8")


def _extract_rule_block(css: str, selector_regex: str) -> str | None:
    """从 css 中抽出第一个匹配 selector 的规则块（不含外层花括号）。

    用于把单条规则隔离出来后再做属性断言（避免跨规则误匹配）。
    """
    pattern = re.compile(selector_regex + r"[^{]*\{([^}]*)\}", re.DOTALL)
    m = pattern.search(css)
    return m.group(1) if m else None


class TestR65FeedbackTextareaFocus(unittest.TestCase):
    """反馈文本框 :focus 浅色规则用 Orange 边框/阴影。"""

    def setUp(self) -> None:
        self.css = _read_css()

    def test_feedback_textarea_focus_has_light_override(self) -> None:
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.feedback-textarea:focus",
        )
        self.assertIsNotNone(
            block,
            "缺失：未找到 [data-theme='light'] .feedback-textarea:focus 规则。",
        )
        assert block is not None
        self.assertRegex(
            block,
            _ORANGE_RGB,
            "反馈文本框 :focus 浅色规则应包含 Orange RGB(217,119,87)。",
        )
        self.assertNotRegex(
            block,
            _IOS_BLUE_RGB,
            "浅色规则块内不应再出现 iOS 蓝 RGB(0,122,255)。",
        )


class TestR65BtnActive(unittest.TestCase):
    """按钮 :active 浅色规则不用 iOS 蓝。"""

    def setUp(self) -> None:
        self.css = _read_css()

    def test_btn_active_has_light_override(self) -> None:
        pattern = re.compile(
            _THEME_LIGHT_PREFIX + r"\s+\.btn(?:-(?:primary|secondary))?:active",
            re.DOTALL,
        )
        self.assertRegex(
            self.css,
            pattern,
            "缺失：未找到 [data-theme='light'] .btn(*):active 规则。",
        )

    def test_btn_active_uses_orange_background(self) -> None:
        """``.btn:active`` 浅色规则的 background 必须是 Orange/Deep Orange。

        允许 ``#c56a4c`` / ``#d97757`` 字面量或 ``rgba(217,119,87,X)``。
        """
        block_pattern = re.compile(
            _THEME_LIGHT_PREFIX + r"\s+\.btn(?:[^{]*:active)[^{]*\{([^}]+)\}",
            re.DOTALL,
        )
        m = block_pattern.search(self.css)
        self.assertIsNotNone(
            m,
            "未找到 [data-theme='light'] .btn(...):active { ... } 规则块。",
        )
        assert m is not None
        block = m.group(1)
        orange_hex = re.compile(r"#(?:d97757|c56a4c)", re.IGNORECASE)
        self.assertTrue(
            orange_hex.search(block) or re.search(_ORANGE_RGB, block),
            ".btn:active 浅色规则应使用 Orange (#d97757/#c56a4c) "
            "或 Orange RGB；当前规则未包含。",
        )


class TestR65Description(unittest.TestCase):
    """``.description`` 浅色规则不用蓝紫渐变。"""

    def setUp(self) -> None:
        self.css = _read_css()

    def test_description_has_light_override(self) -> None:
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.description(?![:.\w-])",
        )
        self.assertIsNotNone(
            block,
            "缺失：未找到 [data-theme='light'] .description 规则。",
        )

    def test_description_uses_orange_border_or_shadow(self) -> None:
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.description(?![:.\w-])",
        )
        assert block is not None
        self.assertRegex(
            block,
            _ORANGE_RGB,
            ".description 浅色规则应至少有一处 Orange RGB（边框/阴影/背景）。",
        )

    def test_description_no_pure_ios_blue_in_light_block(self) -> None:
        """description 浅色块内不应再出现纯蓝 (0,122,255)。

        允许把 Anthropic Cloud Blue (106,155,204) 作为渐变中段保留，
        因为它属于品牌色板。
        """
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.description(?![:.\w-])",
        )
        assert block is not None
        self.assertNotRegex(
            block,
            _IOS_BLUE_RGB,
            "description 浅色规则不应再出现 iOS 蓝 (0,122,255)。",
        )


class TestR65DragOverlays(unittest.TestCase):
    """拖图相关浅色规则不用蓝色发光。"""

    def setUp(self) -> None:
        self.css = _read_css()

    def test_textarea_drag_over_has_light_override(self) -> None:
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.textarea-drag-over",
        )
        self.assertIsNotNone(
            block,
            "缺失：未找到 [data-theme='light'] .textarea-drag-over 规则。",
        )
        assert block is not None
        self.assertRegex(
            block,
            _ORANGE_RGB,
            "textarea-drag-over 浅色规则应使用 Orange RGB。",
        )
        self.assertNotRegex(
            block,
            _IOS_BLUE_RGB,
            "浅色规则块内不应再出现 iOS 蓝。",
        )

    def test_drag_overlay_content_has_light_override(self) -> None:
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.drag-overlay-content",
        )
        self.assertIsNotNone(
            block,
            "缺失：未找到 [data-theme='light'] .drag-overlay-content 规则。",
        )
        assert block is not None
        self.assertRegex(
            block,
            _ORANGE_RGB,
            "drag-overlay-content 浅色规则应使用 Orange RGB。",
        )
        self.assertNotRegex(
            block,
            _IOS_BLUE_RGB,
            "浅色规则块内不应再出现 iOS 蓝。",
        )


class TestR65SettingInputAndSettingsBtnFocus(unittest.TestCase):
    """设置输入框与设置按钮 :focus 浅色规则用 Orange。"""

    def setUp(self) -> None:
        self.css = _read_css()

    def test_setting_input_focus_has_light_override(self) -> None:
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.setting-input:focus",
        )
        self.assertIsNotNone(
            block,
            "缺失：未找到 [data-theme='light'] .setting-input:focus 规则。",
        )
        assert block is not None
        # 允许 #d97757 hex 字面量也算 Orange
        self.assertTrue(
            re.search(r"#d97757", block, re.IGNORECASE)
            or re.search(_ORANGE_RGB, block),
            "setting-input:focus 浅色规则应使用 Orange (#d97757 或 RGB)。",
        )
        self.assertNotRegex(
            block,
            _IOS_BLUE_RGB,
            "浅色规则块内不应再出现 iOS 蓝。",
        )

    def test_settings_btn_focus_has_light_override(self) -> None:
        block = _extract_rule_block(
            self.css,
            _THEME_LIGHT_PREFIX + r"\s+\.settings-btn:focus",
        )
        self.assertIsNotNone(
            block,
            "缺失：未找到 [data-theme='light'] .settings-btn:focus 规则。",
        )
        assert block is not None
        self.assertRegex(
            block,
            _ORANGE_RGB,
            "settings-btn:focus 浅色规则应包含 Orange RGB box-shadow。",
        )
        self.assertNotRegex(
            block,
            _IOS_BLUE_RGB,
            "浅色规则块内不应再出现 iOS 蓝。",
        )


class TestR65SourceRulesStillExist(unittest.TestCase):
    """浅色 override 依赖的深色默认选择器须仍存在。"""

    EXPECTED_DEFAULT_SELECTORS = (
        r"\.feedback-textarea:focus",
        r"\.btn:active",
        r"\.description(?![-:.\w])",
        r"\.textarea-drag-over",
        r"\.drag-overlay-content",
        r"\.setting-input:focus",
        r"\.settings-btn:focus",
    )

    def setUp(self) -> None:
        self.css = _read_css()

    def test_all_default_rules_still_exist(self) -> None:
        for selector in self.EXPECTED_DEFAULT_SELECTORS:
            with self.subTest(selector=selector):
                # 行首锚定：默认（深色）规则的选择器顶格出现；
                # [data-theme=...] 前缀的浅色 override 行首是 "[", 不会误中
                pattern = re.compile(
                    r"^" + selector + r"\b",
                    re.MULTILINE,
                )
                self.assertRegex(
                    self.css,
                    pattern,
                    f"守护：未找到默认（深色）规则 {selector}，"
                    "[data-theme='light'] override 失去了源规则对照，"
                    "可能导致深色模式回归。请检查重构。",
                )


if __name__ == "__main__":
    unittest.main()
