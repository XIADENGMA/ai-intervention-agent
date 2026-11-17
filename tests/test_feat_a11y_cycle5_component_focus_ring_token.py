"""组件 ``:focus-visible`` 必须使用 ``--focus-ring-color`` token。

全局 ``@layer a11y`` 已用 token；列出的组件不得再硬绑 ``--primary-500``，否则浅色主题
focus 色不满足 WCAG 1.4.11。

回归：各 selector 的 ``outline`` 规则含 ``var(--focus-ring-color, ...)``，且全文件
``var(--focus-ring-color`` 引用数不低于既有下限。新组件应沿用同一模式。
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

# 必须用 --focus-ring-color 的 selector
REQUIRED_SELECTORS = [
    ".upload-btn-label",
    ".custom-sound-btn",
]


def _extract_focus_visible_rules(css: str) -> list[tuple[str, str]]:
    """提取 ``selector1:focus-visible[, selector2:focus-visible]* { body }``
    形式所有规则，返回 (selectors_raw, body) 元组列表。

    selectors_raw 是逗号分隔的原始字符串（含 ``:focus-visible``）；body 是
    ``{ ... }`` 内的内容。
    """
    rules: list[tuple[str, str]] = []
    # 匹配 selector chain（可能多个逗号分隔，可能带 :focus-visible）+ 规则体
    # 用非贪心 .*? 跨行匹配大括号内容
    pattern = re.compile(
        r"((?:[\w.#\-:_, \t\n*+~>()=\[\]\"]+?:focus-visible[ \t]*,?[ \t\n]*)+)\{([^{}]*)\}",
        re.MULTILINE,
    )
    for match in pattern.finditer(css):
        rules.append((match.group(1).strip(), match.group(2)))
    return rules


def _has_focus_ring_color_var(body: str) -> bool:
    """检查规则体是否包含 ``var(--focus-ring-color`` 引用。"""
    return "var(--focus-ring-color" in body


class TestRequiredComponentsUseFocusRingColor(unittest.TestCase):
    """列出的组件 ``:focus-visible`` 必须用 ``var(--focus-ring-color)``。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")
        cls.rules = _extract_focus_visible_rules(cls.css)

    def test_each_required_selector_has_focus_ring_color_rule(self) -> None:
        for selector in REQUIRED_SELECTORS:
            with self.subTest(selector=selector):
                matching_rules = [
                    body for (selectors, body) in self.rules if selector in selectors
                ]
                self.assertNotEqual(
                    matching_rules,
                    [],
                    f"组件 {selector}:focus-visible 没找到匹配的 CSS 规则",
                )
                # 至少一条匹配规则必须用 --focus-ring-color
                self.assertTrue(
                    any(_has_focus_ring_color_var(body) for body in matching_rules),
                    f"组件 {selector}:focus-visible 应当用 var(--focus-ring-color, "
                    f"var(--primary-500, fallback)) 三级 fallback，"
                    f"使用 WCAG 合规的 focus 色。当前规则体：\n  "
                    + "\n  ".join(matching_rules),
                )


class TestRegressionFloor(unittest.TestCase):
    """``var(--focus-ring-color`` 引用数不得低于下限（全局 a11y 规则 + 组件规则块）。"""

    def test_focus_ring_color_usage_count_floor(self) -> None:
        css = CSS_PATH.read_text(encoding="utf-8")
        count = css.count("var(--focus-ring-color")
        self.assertGreaterEqual(
            count,
            5,
            f"CSS 中 var(--focus-ring-color) 引用应 ≥ 5（全局规则 1 处 + 组件规则 "
            f"4+ 处）。当前 {count}。若数量下降说明组件迁移被还原。",
        )


if __name__ == "__main__":
    unittest.main()
