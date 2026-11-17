"""任务标签圆环倒计时数字在浅色/深色主题下均达到 WCAG AA（4.5:1）。

7px 数字在未选中标签上对比不足；深色/浅色现用 ``--primary-400`` / ``--primary-700``，圆环样式不变。

测试解析 CSS 变量并按层混合页面、``.container``、``.task-tabs-container``、``.task-tab``（含``.active``）
得到数字所在背景，再算对比度。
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
