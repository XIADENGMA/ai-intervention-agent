"""R985 回归护栏：任务标签圆环里的倒计时数字，两种主题下都达到 WCAG AA（4.5:1）。

背景：数字只有 7px。未选中的标签里，浅色主题写的是 #d4a27f，放在标签的 #faf9f5 上只有 2.15:1；深色主题是
95% 不透明的品牌橙，叠在半透明的标签、标签栏和页面容器上约 4.0:1。README 写着“WCAG 2.1 AA，对比度经过
审计”。用户选定（16A）：用现有色板，深色主题 ``--primary-400``（约 5.1:1），浅色主题 ``--primary-700``
（4.6:1）；圆环不动。

测试沿用 R979 的变量解析与 WCAG 计算，把页面底色、``.container``、``.task-tabs-container``、``.task-tab``
（当前标签再加 ``.task-tab.active``）逐层混合出数字真正所在的背景。
"""

from __future__ import annotations

import unittest

from tests.test_white_on_orange_contrast_r979 import (
    AA,
    _css,
    _over,
    _ratio,
    _resolve,
    _rule,
    _solid,
    _theme,
)

LAYERS = {
    "dark": (".container", ".task-tabs-container", ".task-tab"),
    "light": (
        '[data-theme="light"] .container',
        '[data-theme="light"] .task-tabs-container',
        '[data-theme="light"] .task-tab',
    ),
}
ACTIVE_LAYER = {
    "dark": ".task-tab.active",
    "light": '[data-theme="light"] .task-tab.active',
}
NUMBER = {
    ("dark", False): ".countdown-ring .countdown-number",
    ("dark", True): ".task-tab.active .countdown-ring .countdown-number",
    ("light", False): '[data-theme="light"] .countdown-ring .countdown-number',
    (
        "light",
        True,
    ): '[data-theme="light"] .task-tab.active .countdown-ring .countdown-number',
}


def _desktop(css: str) -> str:
    """The stylesheet without its ``@media`` / ``@supports`` blocks: the rules a desktop window uses."""
    out = []
    index = 0
    while True:
        start = css.find("@", index)
        if start < 0:
            out.append(css[index:])
            return "".join(out)
        out.append(css[index:start])
        brace = css.find("{", start)
        semicolon = css.find(";", start)
        if brace < 0 or (0 <= semicolon < brace):
            index = semicolon + 1
            continue
        depth = 0
        end = brace
        for end in range(brace, len(css)):
            if css[end] == "{":
                depth += 1
            elif css[end] == "}":
                depth -= 1
                if depth == 0:
                    break
        index = end + 1


def _tab_background(css: str, theme: str, active: bool) -> tuple[float, float, float]:
    env = _theme(css, theme)
    background = _solid(_resolve(env["--bg-primary"], env))
    layers = LAYERS[theme] + ((ACTIVE_LAYER[theme],) if active else ())
    for selector in layers:
        value = _resolve(_rule(_desktop(css), selector)["background"], env)
        if value != "transparent":
            background = _over(value, background)
    return background


class TestTheCountdownNumber(unittest.TestCase):
    def test_the_number_reaches_aa_on_its_tab_in_both_themes(self) -> None:
        css = _css()
        for (theme, active), selector in NUMBER.items():
            with self.subTest(theme=theme, active=active):
                env = _theme(css, theme)
                background = _tab_background(css, theme, active)
                number = _over(_resolve(_rule(css, selector)["color"], env), background)
                self.assertGreaterEqual(_ratio(number, background), AA)

    def test_the_numbers_of_tabs_in_the_background_come_from_the_palette(self) -> None:
        css = _css()
        self.assertEqual(
            _rule(css, NUMBER[("dark", False)])["color"], "var(--primary-400)"
        )
        self.assertEqual(
            _rule(css, NUMBER[("light", False)])["color"], "var(--primary-700)"
        )


if __name__ == "__main__":
    unittest.main()
