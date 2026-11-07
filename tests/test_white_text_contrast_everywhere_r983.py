"""R983 回归护栏：页面上任何白字放在不透明背景上，都达到 WCAG AA（4.5:1），两种主题都是。

背景：R979 处理了品牌橙上的白字。用同样的办法扫整张样式表，还剩复制任务 ID 失败时的闪烁提示：
深色主题的 ``--error-500`` 是给深色背景上的文字用的浅红 #f87171，白字放在上面只有 2.77:1；浅色主题的
``--error-500`` 是 #b03d38（5.88:1）。用户选定（15A）：两种主题都用 #b03d38 配白字，记作
``--error-700``。

这条测试把 R979 的单项检查推广到所有规则：按主题解析 CSS 变量，凡是前景是白色、背景是不透明颜色的规则，
都要达到 4.5:1（沿用 R979 的解析与 WCAG 计算）。
"""

from __future__ import annotations

import unittest

from tests.test_white_on_orange_contrast_r979 import (
    AA,
    _css,
    _ratio,
    _resolve,
    _rgba,
    _rule,
    _rules,
    _theme,
)

WHITE = {"#fff", "#ffffff", "white"}


def _white_text_pairs(css: str) -> list[tuple[str, str, str, float]]:
    pairs = []
    for selector, decls in _rules(css):
        if selector.startswith(("@", ":root")) or selector == '[data-theme="light"]':
            continue
        if "color" not in decls or "background" not in decls:
            continue
        for theme in ("dark", "light"):
            if theme == "dark" and selector.startswith('[data-theme="light"]'):
                continue
            env = _theme(css, theme)
            if _resolve(decls["color"], env) not in WHITE:
                continue
            background = _resolve(decls["background"], env)
            try:
                r, g, b, a = _rgba(background)
            except AssertionError:
                continue
            if a != 1.0:
                continue
            pairs.append(
                (theme, selector, background, _ratio((255, 255, 255), (r, g, b)))
            )
    return pairs


class TestWhiteTextEverywhere(unittest.TestCase):
    def test_every_white_text_on_a_solid_background_reaches_aa(self) -> None:
        pairs = _white_text_pairs(_css())
        self.assertGreater(
            len(pairs), 10, "the scan must see the white-text rules of the page"
        )
        low = [
            (theme, selector, bg, round(ratio, 2))
            for theme, selector, bg, ratio in pairs
            if ratio < AA
        ]
        self.assertEqual(low, [])

    def test_the_failed_copy_flash_uses_the_deep_red_in_both_themes(self) -> None:
        css = _css()
        rule = _rule(css, ".task-tab-text.copy-flash-err")
        for theme in ("dark", "light"):
            with self.subTest(theme=theme):
                self.assertEqual(
                    _resolve(rule["background"], _theme(css, theme)), "#b03d38"
                )


if __name__ == "__main__":
    unittest.main()
