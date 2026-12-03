r"""Links in the agent message must not navigate the VS Code webview away.

Policy of ``sanitizePromptHtml``: ``http``/``https`` links open in a new tab with
``noopener noreferrer``. The webview links a relative path to the server and drops ``mailto:``
and ``tel:`` links.

The Rust cutover removed the Python code that this file tested. The page script, its link
policy (``classifyPromptLink`` and ``processLinks``) and the tests that ran it are gone. The link
classes and targets of the page are recorded in the vectors ``ui_render_rules``,
``ui_render_passes`` and ``ui_render_corpus``. Only the two checks of the webview stay. The record is
docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def _extract_function(source: str, marker: str) -> str:
    start = source.find(marker)
    assert start != -1, f"Cannot find function marker: {marker}"
    open_brace = source.find("{", start)
    assert open_brace != -1, f"Cannot find opening brace for: {marker}"
    depth = 1
    index = open_brace + 1
    while index < len(source):
        char = source[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
        index += 1
    raise AssertionError(f"Unbalanced function body for: {marker}")


def test_the_webview_opens_prompt_links_in_a_new_tab_without_opener_or_referrer() -> (
    None
):
    body = _extract_function(
        WEBVIEW_JS.read_text(encoding="utf-8"), "function sanitizePromptHtml("
    )

    assert re.search(r"""['"]target['"],\s*['"]_blank['"]""", body)
    assert re.search(r"""['"]rel['"],\s*['"]noopener noreferrer['"]""", body)


@needs_node
def test_the_webview_links_a_relative_path_to_the_server_and_drops_mail_links() -> None:
    webview = _extract_function(
        WEBVIEW_JS.read_text(encoding="utf-8"), "function normalizeUrl("
    )
    script = (
        "const SERVER_URL = 'http://127.0.0.1:8080';\n"
        f"{webview}\n"
        "const out = {};\n"
        "for (const href of ['src/app.py', 'mailto:a@b.c', 'tel:+123']) {\n"
        "  out[href] = normalizeUrl(href, 'a');\n"
        "}\n"
        "console.log(JSON.stringify(out));\n"
    )
    proc = subprocess.run(
        ["node", "-e", script],
        check=False,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert proc.returncode == 0, f"stdout={proc.stdout!r}\nstderr={proc.stderr!r}"
    assert json.loads(proc.stdout) == {
        "src/app.py": "http://127.0.0.1:8080/src/app.py",
        "mailto:a@b.c": "",
        "tel:+123": "",
    }
