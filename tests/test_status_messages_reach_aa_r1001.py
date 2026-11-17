"""底部与空任务页 ``showStatus`` 文案须达 WCAG AA，且用设计 token 而非写死 iOS 色。

成功走 ``--success-500``；浅色错误用 ``--error-500``，深色错误用 ``--error-300``（
``--error-500`` 在红色卡片上对比不足）。
"""

from __future__ import annotations

import re
import unittest

from tests.test_effective_colours_reach_aa_r992 import (
    AA,
    THEMES,
    El,
    _backdrop,
    _colour,
    _contrast,
    _css,
    _el,
    _env,
    _sheets,
)

TYPES = ("success", "error", "warning", "info")


def _empty(kind: str, theme: str) -> list[El]:
    return [
        _el(f"div#no-content-status-message.status-message.status-{kind}"),
        _el("div#no-content-container.no-content-container"),
        _el("div.container"),
        _el("body.no-content-mode"),
        _el("html", attrs={"data-theme": theme}),
    ]


def _content(kind: str, theme: str) -> list[El]:
    return [
        _el(f"div#status-message.status-message.status-{kind}"),
        _el("div.feedback-group"),
        _el("div#content-container.content"),
        _el("div.container"),
        _el("body"),
        _el("html", attrs={"data-theme": theme}),
    ]


def _config_path(kind: str, theme: str) -> list[El]:
    return [
        _el(f"div#open-config-file-status.config-path-status.is-{kind}"),
        _el("div.setting-item"),
        _el("div.setting-group"),
        _el("div.settings-body"),
        _el("div.settings-content"),
        _el("div#settings-panel.settings-panel"),
        _el("div.container"),
        _el("body"),
        _el("html", attrs={"data-theme": theme}),
    ]


def _clear_images(theme: str, states: tuple[str, ...] = ()) -> list[El]:
    return [
        _el("button#clear-all-images-btn.clear-all-images-btn", states),
        _el("div.image-preview-header"),
        _el("div#image-preview-container.image-preview-container"),
        _el("div.feedback-group"),
        _el("div#content-container.content"),
        _el("div.container"),
        _el("body"),
        _el("html", attrs={"data-theme": theme}),
    ]


class TestTheOtherRedAndGreenTexts(unittest.TestCase):
    """The config file path's status line and "clear all images" used the same iOS colours."""

    def test_the_config_path_status_reaches_aa(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            for kind in ("error", "success"):
                with self.subTest(theme=theme, kind=kind):
                    chain = _config_path(kind, theme)
                    self.assertGreaterEqual(_contrast(rules, chain, theme), AA)

    def test_clear_all_images_reaches_aa_and_stays_red_in_the_light_theme(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            for states in ((), ("hover",)):
                with self.subTest(theme=theme, states=states):
                    chain = _clear_images(theme, states)
                    self.assertGreaterEqual(_contrast(rules, chain, theme), AA)
        self.assertEqual(
            _colour(rules, _clear_images("light"), _env("light")), "#b03d38"
        )


class TestEveryStatusMessageReachesAA(unittest.TestCase):
    def test_both_pages_both_themes_every_kind(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            for kind in TYPES:
                for page, chain in (
                    ("empty", _empty(kind, theme)),
                    ("content", _content(kind, theme)),
                ):
                    with self.subTest(theme=theme, kind=kind, page=page):
                        self.assertGreaterEqual(_contrast(rules, chain, theme), AA)


class TestTheColoursComeFromTokens(unittest.TestCase):
    def test_no_rule_writes_the_old_ios_colours(self) -> None:
        for hex_value in ("#34c759", "#ff453a"):
            with self.subTest(colour=hex_value):
                self.assertNotIn(hex_value, _css().lower())

    def test_each_theme_resolves_to_the_chosen_token(self) -> None:
        rules = _sheets()
        for theme, kind, expected in (
            ("dark", "success", "#22c55e"),
            ("light", "success", "#506840"),
            ("dark", "error", "#fca5a5"),
            ("light", "error", "#b03d38"),
        ):
            with self.subTest(theme=theme, kind=kind):
                self.assertEqual(
                    _colour(rules, _empty(kind, theme), _env(theme)), expected
                )

    def test_the_new_token_lives_only_in_a_definition(self) -> None:
        css = _css()
        self.assertRegex(css, r"--error-300:\s*#fca5a5;")
        bodies = re.sub(r"--[\w-]+:\s*#[0-9a-fA-F]{3,8};", "", css).lower()
        self.assertNotIn("#fca5a5", bodies)


class TestTheBackdropsAreWhatTheBrowserShowed(unittest.TestCase):
    """Chrome 156 量得的旧色参考值（色调未改，仅来源改为变量）。"""

    def test_the_error_tint_over_the_card(self) -> None:
        rules = _sheets()
        for theme, expected in (("light", (250, 235, 230)), ("dark", (63, 48, 45))):
            got = _backdrop(rules, _empty("error", theme), _env(theme))
            with self.subTest(theme=theme):
                self.assertEqual(tuple(round(c) for c in got), expected)


if __name__ == "__main__":
    unittest.main()
