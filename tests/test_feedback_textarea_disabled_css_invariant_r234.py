"""Disabled feedback textarea visuals live in CSS, not JS inline styles.

Buttons use ``:disabled`` rules; the textarea had dark-theme-only inline hex that broke light theme.
This file locks dark and light ``.feedback-textarea:disabled`` rules, including light-theme
``!important`` where the enabled rule also uses it.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CSS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _extract_rule_block(css: str, selector_re: str) -> str:
    match = re.search(rf"{selector_re}\s*\{{([^}}]+)\}}", css)
    assert match is not None, f"Cannot find CSS rule matching: {selector_re}"
    return match.group(1)


class TestDarkThemeDisabledRule(unittest.TestCase):
    def test_default_disabled_selector_exists(self) -> None:
        css = _read(CSS_PATH)
        self.assertRegex(
            css,
            r"\.feedback-textarea:disabled",
            msg=(
                "必须有 .feedback-textarea:disabled 规则。"
                "缺失时去掉 JS inline 后禁用与启用视觉相同，"
                "用户察觉不到 textarea 被禁用。"
            ),
        )

    def test_default_disabled_rule_has_visual_cues(self) -> None:
        css = _read(CSS_PATH)
        block = _extract_rule_block(css, r"\.feedback-textarea:disabled")
        for prop in ("background", "color", "cursor", "border-color"):
            self.assertIn(
                prop,
                block,
                msg=(
                    f"深色模式 .feedback-textarea:disabled 必须"
                    f"声明 {prop}; 缺失会让禁用视觉漏掉关键提示 (cursor: not-allowed"
                    "是悬停提示，background/color/border 是静态视觉，缺一不可)。"
                ),
            )


class TestLightThemeDisabledRule(unittest.TestCase):
    def test_light_disabled_selector_exists(self) -> None:
        css = _read(CSS_PATH)
        self.assertRegex(
            css,
            r'\[data-theme="light"\]\s+\.feedback-textarea:disabled',
            msg=(
                "必须有 [data-theme='light'] .feedback-textarea:disabled 规则。"
                "启用规则用了 !important 时，"
                "须用同 specificity + !important 的 :disabled 规则，"
                "否则浅色主题禁用视觉与启用一致。"
            ),
        )

    def test_light_disabled_rule_uses_important(self) -> None:
        css = _read(CSS_PATH)
        block = _extract_rule_block(
            css,
            r'\[data-theme="light"\]\s+\.feedback-textarea:disabled,?\s*'
            r'\n?\s*\[data-theme="light"\]\s+textarea\.feedback-textarea:disabled',
        )
        self.assertIn(
            "!important",
            block,
            msg=(
                "浅色模式 :disabled 规则必须用 !important, 否则启用"
                "规则的 'background: var(--bg-input, #e8e6dc) !important' 永远赢, "
                "禁用视觉退化为零。"
            ),
        )

    def test_light_disabled_rule_has_visual_cues(self) -> None:
        css = _read(CSS_PATH)
        block = _extract_rule_block(
            css,
            r'\[data-theme="light"\]\s+\.feedback-textarea:disabled,?\s*'
            r'\n?\s*\[data-theme="light"\]\s+textarea\.feedback-textarea:disabled',
        )
        for prop in ("background", "color", "cursor", "border-color"):
            self.assertIn(prop, block)


class TestUsesThemeAgnosticRgba(unittest.TestCase):
    """禁用规则用 rgba，不用 brand-color 字面 hex。"""

    def test_dark_disabled_uses_rgba(self) -> None:
        css = _read(CSS_PATH)
        block = _extract_rule_block(css, r"\.feedback-textarea:disabled")
        self.assertIn(
            "rgba(",
            block,
            msg=(
                "深色模式 :disabled 规则推荐用 rgba 半透明 (例如 "
                "rgba(255,255,255,0.02))而非 hex 直写，避免 brand-color "
                "drift 检测。若改用 var(--xxx) 等 design token，"
                "请同步更新此测试或移除。"
            ),
        )

    def test_light_disabled_uses_rgba(self) -> None:
        css = _read(CSS_PATH)
        block = _extract_rule_block(
            css,
            r'\[data-theme="light"\]\s+\.feedback-textarea:disabled,?\s*'
            r'\n?\s*\[data-theme="light"\]\s+textarea\.feedback-textarea:disabled',
        )
        self.assertIn("rgba(", block)


if __name__ == "__main__":
    unittest.main()
