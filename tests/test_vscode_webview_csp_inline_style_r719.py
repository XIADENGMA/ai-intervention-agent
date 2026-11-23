"""The VS Code webview must not rely on CSP-blocked inline styles.

CSP is ``style-src ${cspSource}`` without ``'unsafe-inline'``. Inline ``style`` attributes
are refused and reported, and the layout they were meant to give is missing.
Tests lock the sources to class-based styling instead.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_DIR = REPO_ROOT / "packages" / "vscode"
WEBVIEW_TS = VSCODE_DIR / "webview.ts"
WEBVIEW_CSS = VSCODE_DIR / "webview.css"

FIRST_PARTY_WEBVIEW_JS = (
    "webview-ui.js",
    "slash-commands.js",
    "webview-state.js",
    "webview-helpers.js",
    "webview-notify-core.js",
    "webview-settings-ui.js",
    "tri-state-panel.js",
    "tri-state-panel-loader.js",
    "tri-state-panel-bootstrap.js",
    "prism-bootstrap.js",
    "i18n.js",
)


def _html_template() -> str:
    source = WEBVIEW_TS.read_text(encoding="utf-8")
    start = source.index("return `<!DOCTYPE html>")
    end = source.index("</html>`", start)
    return source[start:end]


def test_webview_html_template_has_no_inline_style_attributes() -> None:
    template = _html_template()
    template = re.sub(r"<script\b.*?</script>", "", template, flags=re.DOTALL)
    template = re.sub(r"<!--.*?-->", "", template, flags=re.DOTALL)

    offenders = re.findall(r"<[a-zA-Z][^<>]*?\sstyle\s*=[^<>]*>", template)

    assert offenders == []


def test_first_party_webview_scripts_do_not_emit_inline_style_attributes() -> None:
    offenders: list[str] = []
    for name in FIRST_PARTY_WEBVIEW_JS:
        path = VSCODE_DIR / name
        assert path.exists(), f"first-party webview script renamed or removed: {name}"
        text = path.read_text(encoding="utf-8")
        for match in re.finditer(r"""\sstyle\s*=\s*[\\'"`]""", text):
            line = text.count("\n", 0, match.start()) + 1
            offenders.append(f"{name}:{line}")

    assert offenders == []


def test_intended_layout_lives_in_css_instead_of_inline_styles() -> None:
    css = WEBVIEW_CSS.read_text(encoding="utf-8")

    actions = re.search(
        r"\.settings-bark-base-url-actions\s*\{([^}]*)\}", css, flags=re.DOTALL
    )
    assert actions, "webview.css must define .settings-bark-base-url-actions"
    for declaration in (
        "display: flex",
        "flex-wrap: wrap",
        "gap: 8px",
        "margin-top: 4px",
    ):
        assert declaration in actions.group(1)

    countdown = re.search(
        r"\.settings-field input#feedbackCountdown\s*\{([^}]*)\}",
        css,
        flags=re.DOTALL,
    )
    assert countdown, "webview.css must size #feedbackCountdown"
    assert "max-width: 100px" in countdown.group(1)

    template = _html_template()
    assert 'class="settings-bark-base-url-actions">' in template
    assert re.search(r'<input type="number" id="feedbackCountdown"[^>]*>', template)
