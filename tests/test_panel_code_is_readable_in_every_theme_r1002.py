"""R1002 回归护栏：VS Code 面板里的代码在浅色和深色主题下都看得清（WCAG AA）。

背景：面板的代码块用 VS Code 编辑器的背景（``.markdown-content pre { background:
var(--vscode-editor-background) }``，``webview.css`` 在 ``prism.min.css`` 之后加载），但 ``prism.min.css``
是深色的 okaidia 主题，面板没有给浅色主题配任何 token 颜色。在浏览器里按 Light+ 的变量渲染出来：
标点和运算符 ``#f8f8f2`` 1.07:1（白底上几乎看不见），函数 ``#e6db74`` 1.42:1，字符串 ``#a6e22e`` 1.55:1，
关键字 ``#66d9ef`` 1.65:1，数字 2.84:1，注释 3.19:1，属性 3.79:1，每个字下面还有一层深色 ``text-shadow``；
深色主题里属性 ``#f92672`` 在 Dark+ 上是 4.4:1。网页那边 R992 已经修过同一件事（25A）。

修正：``body.vscode-light`` 和 ``body.vscode-high-contrast-light`` 下 token 用与网页浅色主题相同的颜色、
去掉 ``text-shadow``；属性一组在深色主题里换成 ``#ff6188``。

测试用 R992 的层叠解析，读面板自己的 ``prism.min.css`` + ``webview.css``，把几种常见主题的编辑器背景
当作 ``--vscode-editor-background``，检查每一种有颜色的 token。
"""

from __future__ import annotations

import functools
import re
import unittest
from pathlib import Path

from tests.test_css_orphan_selectors_r743 import is_produced, vscode_haystack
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
    # Only the tokens the panel's Prism can produce (R743's test of a class being produced).
    return {name for name in names if is_produced(name, vscode_haystack())}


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
            {"keyword", "function", "string", "punctuation", "comment", "property"},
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
