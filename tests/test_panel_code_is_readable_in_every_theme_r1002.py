"""VS Code 面板代码块在浅/深主题下须满足 WCAG AA 对比度。

``webview.css`` 覆盖 ``prism.min.css`` 的 okaidia 默认色；浅色主题须有独立 token 色并去掉
``text-shadow``。测试叠放面板 CSS，用常见编辑器背景检查各 token 对比度。
"""

from __future__ import annotations

import functools
import re
import unittest
from pathlib import Path

from tests.test_effective_colours_reach_aa_r992 import (
    AA,
    El,
    _backdrop,
    _colour,
    _declared,
    _el,
    _strip,
    _top_rules,
)
from tests.test_white_on_orange_contrast_r979 import _over, _ratio

PANEL = Path(__file__).resolve().parents[1] / "packages" / "vscode"

LIGHT_EDITORS = {
    "Light+": "#ffffff",
    "Quiet Light": "#f5f5f5",
    "Solarized Light": "#fdf6e3",
}
DARK_EDITORS = {
    "Dark+": "#1e1e1e",
    "Dark Modern": "#1f1f1f",
    "Monokai": "#272822",
    "High Contrast": "#000000",
}
LIGHT_BODIES = ("vscode-light", "vscode-high-contrast-light")
DARK_BODIES = ("vscode-dark", "vscode-high-contrast")


@functools.cache
def _rules() -> tuple:
    prism = _strip((PANEL / "prism.min.css").read_text(encoding="utf-8"))
    panel = _strip((PANEL / "webview.css").read_text(encoding="utf-8"))
    return tuple(_top_rules(prism) + _top_rules(panel))


def _tokens() -> set[str]:
    names: set[str] = set()
    for selectors, decls in _rules():
        if "color" in decls:
            for selector in selectors:
                names.update(re.findall(r"\.token\.([\w-]+)$", selector))
    # The panel loads the grammars of about thirty languages when a block asks for one, so
    # no script in the panel lists the token classes that can appear. Every colored class counts.
    return names


def _chain(first: str, body: str) -> list[El]:
    return [
        _el(first),
        _el("code.language-javascript"),
        _el("pre.language-javascript"),
        _el("div.markdown-content"),
        _el(f"body.{body}"),
        _el("html"),
    ]


def _coloured_here(chain: list[El]) -> bool:
    # A token our CSS does not colour takes the VS Code theme's text colour: the theme's business.
    return _declared(_rules(), chain, 0, ("color",)) is not None


def _ratio_on(chain: list[El], editor: str) -> float:
    env = {"--vscode-editor-background": editor}
    backdrop = _backdrop(_rules(), chain[2:], env)
    return _ratio(_over(_colour(_rules(), chain, env), backdrop), backdrop)


class TestTheTokensReachAA(unittest.TestCase):
    def test_the_token_list_is_the_okaidia_set(self) -> None:
        self.assertGreaterEqual(
            _tokens(),
            {
                "keyword",
                "function",
                "string",
                "punctuation",
                "comment",
                "property",
                "builtin",
                "char",
                "deleted",
                "variable",
            },
        )

    def test_every_token_in_the_light_themes(self) -> None:
        for body in LIGHT_BODIES:
            for name, editor in LIGHT_EDITORS.items():
                for token in sorted(_tokens()):
                    chain = _chain(f"span.token.{token}", body)
                    if not _coloured_here(chain):
                        continue
                    with self.subTest(body=body, theme=name, token=token):
                        self.assertGreaterEqual(_ratio_on(chain, editor), AA)

    def test_every_token_in_the_dark_themes(self) -> None:
        for body in DARK_BODIES:
            for name, editor in DARK_EDITORS.items():
                for token in sorted(_tokens()):
                    chain = _chain(f"span.token.{token}", body)
                    if not _coloured_here(chain):
                        continue
                    with self.subTest(body=body, theme=name, token=token):
                        self.assertGreaterEqual(_ratio_on(chain, editor), AA)


class TestTheLightThemesDropTheShadow(unittest.TestCase):
    def test_pre_and_code_have_no_text_shadow(self) -> None:
        for body in LIGHT_BODIES:
            nodes = _chain("x", body)[1:]
            for label, index in (("code", 0), ("pre", 1)):
                with self.subTest(body=body, element=label):
                    self.assertEqual(
                        _declared(_rules(), nodes, index, ("text-shadow",)), "none"
                    )

    def test_the_dark_themes_keep_okaidia_shadow(self) -> None:
        nodes = _chain("x", "vscode-dark")[2:]
        self.assertNotEqual(_declared(_rules(), nodes, 0, ("text-shadow",)), "none")


if __name__ == "__main__":
    unittest.main()
