"""Bold and italic work next to CJK text on the page and in the panel renderer.

CommonMark closes ``*`` runs only when they are right-flanking. Punctuation beside letters is one-sided flanking,
so strings like ``**说明：**内容`` never became emphasis and the page showed literal asterisks. The panel path using
Python-Markdown was fine; the page and panel ``marked`` fallback were not.

``DOMSecurity.cjkFriendlyEmphasis`` (page ``dom-security.js``, panel ``webview-ui.js``) extends ``marked`` so Han,
Hiragana, Katakana, Hangul, or Bopomofo can satisfy the other side of punctuation (commonmark-spec#650). Non-CJK text
still uses stock ``marked``.

The extension also caps quadratic closing scans on unclosed emphasis runs.

Node tests run the real helpers against the bundled ``marked`` files.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def extract_function(source: str, name: str) -> str:
    start = source.index(f"function {name}(")
    open_brace = source.index("{", start)
    depth = 1
    index = open_brace + 1
    while depth:
        char = source[index]
        depth += (char == "{") - (char == "}")
        index += 1
    return source[start:index]


class TestTheCodeIsWhereItHasToBe:
    def test_the_panel_calls_its_own_copy(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        # scanBudget limits how much work marked can do per call
        assert "function cjkFriendlyEmphasis(scanBudget = 10000000) {" in source
        assert "cjkFriendlyEmphasis()" in extract_function(
            source, "configureMarkedOnce"
        )
