"""VS Code webview lazy bundles load once per path through shared load/error events.

Concurrent callers must not start separate 50 ms polling loops for the same script path.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _source() -> str:
    return WEBVIEW_UI_JS.read_text(encoding="utf-8")


def _helper_body(source: str) -> str:
    # End at the next top-level function.
    start = source.index("  function loadLazyScriptOnce(")
    end = source.index("  function parseRgbColor(", start)
    return source[start:end]


def test_lazy_script_loader_uses_load_error_events_with_timeout_guard() -> None:
    source = _source()
    helper = _helper_body(source)

    assert "script.addEventListener('load', onLoad, { once: true })" in helper
    assert "script.addEventListener('error', onError, { once: true })" in helper
    assert "script.removeEventListener('load', onLoad)" in helper
    assert "script.removeEventListener('error', onError)" in helper
    assert "timer = setTimeout(checkAndFinish" in helper
    assert "clearTimeout(timer)" in helper
    assert "script.setAttribute('nonce', CSP_NONCE)" in helper
    assert "document.head.appendChild(script)" in helper


def test_lazy_script_loader_replaces_duplicate_script_polling_loops() -> None:
    source = _source()

    assert "setTimeout(tick, 50)" not in source

    expected_calls = {
        "aiia-lottie-script": "LOTTIE_LIB_URL",
        "aiia-marked-script": "MARKED_JS_URL",
        "aiia-prism-script": "PRISM_JS_URL",
        "aiia-code-highlight-script": "CODE_HIGHLIGHT_JS_URL",
        "aiia-strip-markdown-script": "STRIP_MARKDOWN_JS_URL",
        "aiia-notify-core-script": "NOTIFY_CORE_JS_URL",
        "aiia-settings-ui-script": "SETTINGS_UI_JS_URL",
    }
    for script_id, url_const in expected_calls.items():
        pattern = re.compile(
            r"loadLazyScriptOnce\(\s*"
            + re.escape(f"'{script_id}'")
            + r",\s*"
            + re.escape(url_const)
            + r",",
            re.MULTILINE,
        )
        assert pattern.search(source), (
            f"{script_id} should load through loadLazyScriptOnce"
        )


def test_lottie_failure_still_clears_cached_promise_for_recovery() -> None:
    source = _source()

    assert "if (!ok) lottieLoadPromise = null" in source
