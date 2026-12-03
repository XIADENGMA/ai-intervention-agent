r"""The image policy of the VS Code webview.

The webview sanitises the rendered message (``sanitizePromptHtml``): for an ``<img>`` its
``normalizeUrl(url, 'img')`` keeps an in-page ``#`` reference, ``data:image/*``, a same-origin path
and whatever the URL parser reads as http(s), and removes the image otherwise.

The tests run the real ``normalizeUrl``, cut out of ``packages/vscode/webview-ui.js``, over 200-odd
destinations (every scheme the policy has an opinion about, each with the spellings a browser reads
as the same thing: upper case, a tab or a newline inside the scheme, a leading control character or
no-break space, backslashes). They hold the hand-written decisions, and the policy for a source that
is not text.

The Rust cutover removed the Python code that this file tested. Only the checks of the image policy of the panel stay. The checks that ran the page and its renderer are gone. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from functools import lru_cache
from pathlib import Path
from typing import Any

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


KEEP = [
    "https://example.com/a.png",
    "http://example.com/a.png?x=1&y=2#frag",
    "HTTPS://EXAMPLE.COM/A.PNG",
    "//cdn.example.com/a.png",
    "  https://example.com/padded.png  ",
    "https://example.com/with space.png",
    "https://user:pw@example.com/a.png",
    # the page's own origin: an uploaded or generated image the server hands out
    "/api/local-image?path=a.png",
    "/static/a.png",
    "a.png",
    "./a.png",
    "../a.png",
    # an inline image
    "data:image/png;base64,iVBORw0KGgo=",
    "DATA:IMAGE/PNG;base64,AAAA",
    "  data:image/gif;base64,R0lGODlh",
    "data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9IndpbmRvdy5fX3hzcz0yMDAiIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyI+PC9zdmc+",
    "#top",
]
DROP = [
    "",
    "   ",
    "\t\n",
    "javascript:alert(1)",
    "javascript:window.__xss=9",
    "JaVaScRiPt:alert(1)",
    "  javascript:alert(1)",
    "java\tscript:alert(1)",
    "java\nscript:alert(1)",
    "\x01javascript:alert(1)",
    "\u00a0javascript:alert(1)",
    "vbscript:msgbox(1)",
    "VBSCRIPT:msgbox(1)",
    "data:text/html,<b>x</b>",
    "data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==",
    "data:application/javascript,alert(1)",
    "data:,hello",
    "file:///etc/passwd",
    "blob:https://example.com/00000000-0000-0000-0000-000000000000",
    "about:blank",
    "ftp://example.com/a.png",
    "ws://example.com/a.png",
    "vscode://file/Users/me/x.py:1",
    "chrome-extension://abcdef/a.png",
    "view-source:https://example.com/",
    "mailto:dev@example.com",
    "tel:+8613800000000",
    "x:y",
    # the URL parser refuses these outright (no host, a space in the host, a bracket never closed)
    "http://",
    "https://[::1",
    "http://exa mple.com/a.png",
]

# every scheme the policy has an opinion about, in the spellings a browser reads the same way
_BASES = [
    "javascript:alert(1)",
    "vbscript:msgbox(1)",
    "data:image/png;base64,AAAA",
    "data:image/svg+xml,%3Csvg/%3E",
    "data:text/html,x",
    "file:///etc/passwd",
    "blob:https://example.com/x",
    "ftp://example.com/a.png",
    "https://example.com/a.png",
    "http://example.com/a.png",
    "//example.com/a.png",
    "/local/a.png",
    "a.png",
    "#top",
    "mailto:a@b.c",
    "about:blank",
    "x:y",
]
_SPELLINGS = [
    lambda s: s,
    lambda s: s.upper(),
    lambda s: " " + s,
    lambda s: s + " ",
    lambda s: "\t" + s,
    lambda s: "\n" + s,
    lambda s: "\x01" + s,
    lambda s: "\u00a0" + s,
    lambda s: "\ufeff" + s,
    lambda s: s.replace(":", "\t:", 1),
    lambda s: s[:2] + "\n" + s[2:],
    lambda s: s.replace("/", "\\"),
]
CORPUS = sorted(
    {*KEEP, *DROP, *(spell(base) for base in _BASES for spell in _SPELLINGS)}
    # a leading "/" is taken as a path before the URL parser sees it, whatever follows
    | {"/\\:", "/\\", "/\t/evil.example/a.png"}
)


HARNESS = r"""
const vm = require('vm');
const ORIGIN = 'http://127.0.0.1:8081';
const webview = vm.createContext({ String, URL, SERVER_URL: ORIGIN });
vm.runInContext(process.env.R886_WEBVIEW + '\nthis.normalizeUrl = normalizeUrl;', webview);

const cases = JSON.parse(process.env.R886_CASES);
const decide = (value) => (webview.normalizeUrl(value, 'img') ? 'keep' : 'drop');
const payload = {};
payload.decisions = cases.corpus.map((src) => ({ src, webview: decide(src) }));
payload.nonStrings = [null, undefined, 42, {}, []].map((value) => ({ webview: decide(value) }));
process.stdout.write(JSON.stringify(payload));
"""


@lru_cache(maxsize=1)
def _run() -> dict[str, Any]:
    webview_source = _extract_function(
        WEBVIEW_JS.read_text(encoding="utf-8"), "function normalizeUrl("
    )
    env = {
        **os.environ,
        "R886_WEBVIEW": webview_source,
        "R886_CASES": json.dumps({"corpus": CORPUS}),
    }
    proc = subprocess.run(
        ["node", "-e", HARNESS],
        env=env,
        check=False,
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert proc.returncode == 0, f"stdout={proc.stdout!r}\nstderr={proc.stderr!r}"
    parsed: dict[str, Any] = json.loads(proc.stdout)
    return parsed


def _decision(src: str) -> dict[str, str]:
    for entry in _run()["decisions"]:
        if entry["src"] == src:
            return entry  # type: ignore[no-any-return]
    raise AssertionError(f"no result for {src!r}")


# ---------------------------------------------------------------------------
# the rule, on hand-written destinations
# ---------------------------------------------------------------------------


@needs_node
@pytest.mark.parametrize("src", KEEP)
def test_these_destinations_stay_in_the_page(src: str) -> None:
    entry = _decision(src)
    assert entry["webview"] == "keep", entry


@needs_node
@pytest.mark.parametrize("src", DROP)
def test_these_destinations_never_stay_in_the_page(src: str) -> None:
    entry = _decision(src)
    assert entry["webview"] == "drop", entry


@needs_node
def test_a_source_that_is_not_text_is_dropped() -> None:
    assert _run()["nonStrings"] == [{"webview": "drop"}] * 5


# ---------------------------------------------------------------------------
# the two clients, decision for decision
# ---------------------------------------------------------------------------


@needs_node
def test_the_corpus_is_big_enough_to_mean_something() -> None:
    assert len(CORPUS) > 200
    decisions = {entry["webview"] for entry in _run()["decisions"]}
    assert decisions == {"keep", "drop"}
