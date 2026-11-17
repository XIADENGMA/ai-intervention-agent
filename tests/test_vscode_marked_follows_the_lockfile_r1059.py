r"""VS Code panel ``marked`` matches the lockfile and the Web UI bundle.

The panel renders Markdown when the server sends none. Older ``marked`` had XSS-prone
alt handling and multi-second parse stalls. Checks: version matches lockfile, bytes
match ``static/js/marked.js``, runtime parse behavior via Node.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PANEL_MARKED = REPO_ROOT / "packages" / "vscode" / "marked.min.js"
PAGE_MARKED = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "marked.js"
)
LOCKFILE = REPO_ROOT / "package-lock.json"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const spec = JSON.parse(fs.readFileSync(0, 'utf8'));
// the webview loads the bundle with a <script> tag: there is no module and no exports
const sandbox = vm.createContext({});
vm.runInContext(fs.readFileSync(spec.marked, 'utf8'), sandbox);
const marked = sandbox.marked;
if (!marked || typeof marked.parse !== 'function') {
  throw new Error('the bundle did not define a global marked.parse');
}
const started = process.hrtime.bigint();
const html = marked.parse(spec.markdown);
const ms = Number((process.hrtime.bigint() - started) / 1000000n);
process.stdout.write(JSON.stringify({ html, ms }));
"""


def _render(markdown: str, *, timeout: float = 20.0) -> dict:
    try:
        proc = subprocess.run(
            ["node", "-e", HARNESS],
            input=json.dumps({"marked": str(PANEL_MARKED), "markdown": markdown}),
            check=False,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        pytest.fail(
            f"the panel's marked.parse did not finish within {timeout:g}s on "
            f"{len(markdown)} characters of input"
        )
    assert proc.returncode == 0, proc.stderr
    return json.loads(proc.stdout)


def _version_of(path: Path) -> str:
    header = path.read_text(encoding="utf-8")[:300]
    match = re.search(r"marked v(\d+\.\d+\.\d+)", header)
    assert match, header
    return match.group(1)


def test_the_panel_bundle_is_the_release_the_lockfile_pins() -> None:
    locked = json.loads(LOCKFILE.read_text(encoding="utf-8"))["packages"][
        "node_modules/marked"
    ]["version"]

    assert _version_of(PANEL_MARKED) == locked, (
        f"packages/vscode/marked.min.js is marked {_version_of(PANEL_MARKED)} but "
        f"package-lock.json resolves {locked}; copy node_modules/marked/lib/marked.umd.js "
        "over it (and over src/ai_intervention_agent/static/js/marked.js, then run "
        "scripts/precompress_static.py)"
    )


def test_the_panel_bundle_is_the_copy_the_page_loads() -> None:
    assert PANEL_MARKED.read_bytes() == PAGE_MARKED.read_bytes(), (
        "packages/vscode/marked.min.js and src/ai_intervention_agent/static/js/marked.js "
        f"differ (panel {_version_of(PANEL_MARKED)}, page {_version_of(PAGE_MARKED)}); "
        "copy node_modules/marked/lib/marked.umd.js over both"
    )


@needs_node
def test_the_bundle_defines_a_global_marked_the_way_the_webview_loads_it() -> None:
    result = _render("# title\n\n- one\n- two\n")

    assert "<h1>title</h1>" in result["html"]
    assert result["html"].count("<li>") == 2


@needs_node
@pytest.mark.parametrize(
    "alt",
    [
        'a" onerror=alert(1) x="',
        'a" style="position:fixed;inset:0;width:100vw;height:100vh" x="',
        "a<script>alert(1)</script>",
    ],
    ids=["handler", "style_overlay", "angle_brackets"],
)
def test_an_image_alt_text_cannot_add_attributes(alt: str) -> None:
    html = _render(f"![{alt}](p.png)")["html"]

    names = {
        name
        for tag in re.findall(r"<[^>]*>", html)
        for name in re.findall(r"\s([A-Za-z-]+)(?==)", re.sub(r'"[^"]*"', '""', tag))
    }
    assert names <= {"src", "alt", "title"}, html
    assert "<script" not in html, html


@needs_node
@pytest.mark.parametrize(
    ("name", "markdown"),
    [
        pytest.param("link_title", "a[b](c" * 4000, id="link_title"),
        pytest.param(
            "link_unicode_whitespace",
            "[a](" + "\u2003" * 4000,
            id="link_unicode_whitespace",
        ),
    ],
)
def test_short_inputs_cannot_hang_the_panel(name: str, markdown: str) -> None:
    result = _render(markdown)

    assert result["ms"] < 2000, f"{name}: {result['ms']} ms for {len(markdown)} chars"
