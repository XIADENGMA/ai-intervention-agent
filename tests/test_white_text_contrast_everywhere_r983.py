"""White text on opaque backgrounds must meet WCAG AA (4.5:1) in both themes.

A stylesheet scan found copy-task-ID failure flashes: dark-theme ``--error-500``
(#f87171) with white text was 2.77:1. Both themes now use #b03d38 on white
(``--error-700``).

Resolves CSS variables per theme; any rule with white foreground and opaque
background must pass 4.5:1.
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
