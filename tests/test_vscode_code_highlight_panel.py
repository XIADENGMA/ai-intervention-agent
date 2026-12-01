"""The VS Code panel colors code in the same languages as the Web UI page, with the same size limit.

The panel runs the same ``prism.min.js`` as the page, so it had the same two faults: only JavaScript, CSS and HTML
had colors, and one huge block could freeze the panel. ``code-highlight.js`` and the files in
``prism-components`` live in ``static/js`` and are mirrored byte for byte into ``packages/vscode`` by
``scripts/package_vscode_vsix.mjs``, as the files of the tri-state panel are.

The behavior tests run the real ``ensurePrismLoaded`` of ``webview-ui.js`` in Node, with a fake webview that answers each
``<script>`` from the files of the extension and refuses a script without the nonce, as the webview policy does.
"""

from __future__ import annotations

import hashlib
import json
import re
import shutil
from pathlib import Path

import pytest

from tests.test_code_highlight_languages import SAMPLES
from tests.test_code_highlight_limits import (
    COMPONENTS,
    MAX_CODE_CHARS,
    REPO_ROOT,
    STATIC_JS,
    run_node,
)

PANEL = REPO_ROOT / "packages" / "vscode"
PANEL_COMPONENTS = PANEL / "prism-components"
WEBVIEW_UI = PANEL / "webview-ui.js"
WEBVIEW_TS = PANEL / "webview.ts"
PACKAGER = REPO_ROOT / "scripts" / "package_vscode_vsix.mjs"
NOT_MIRRORED = {"prism-css.min.js", "prism-javascript.min.js"}
NONCE = "panel-nonce"
PYTHON = "def f(x):\n    return x + 1  # note"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def mirrored_components() -> list[Path]:
    return sorted(
        path
        for path in COMPONENTS.glob("prism-*.min.js")
        if path.name not in NOT_MIRRORED
    )


def test_the_panel_has_a_copy_of_the_script_and_of_every_component() -> None:
    pairs = [(STATIC_JS / "code-highlight.js", PANEL / "code-highlight.js")]
    pairs += [(path, PANEL_COMPONENTS / path.name) for path in mirrored_components()]
    assert len(pairs) > 2
    for source, copy in pairs:
        assert copy.exists(), (
            f"{copy.relative_to(REPO_ROOT)} is missing; run node scripts/package_vscode_vsix.mjs"
        )
        assert sha256(source) == sha256(copy), (
            f"{copy.relative_to(REPO_ROOT)} drifted from {source.relative_to(REPO_ROOT)}; "
            "edit the source and copy it over"
        )


def test_the_panel_has_no_component_that_the_page_does_not_have() -> None:
    expected = {path.name for path in mirrored_components()}
    found = {path.name for path in PANEL_COMPONENTS.iterdir()}
    assert found == expected


def test_the_extension_ships_the_script_and_the_components() -> None:
    files = json.loads((PANEL / "package.json").read_text(encoding="utf-8"))["files"]
    assert "code-highlight.js" in files
    assert "prism-components/**" in files
    packager = PACKAGER.read_text(encoding="utf-8")
    include_list = packager.split("const includeList = [", 1)[1].split("];", 1)[0]
    assert '"code-highlight.js"' in include_list
    assert '"prism-components"' in include_list


def test_the_packager_mirrors_what_this_test_mirrors() -> None:
    packager = PACKAGER.read_text(encoding="utf-8")
    skipped = packager.split("CODE_HIGHLIGHT_NOT_MIRRORED = new Set([", 1)[1]
    skipped = skipped.split("]);", 1)[0]
    assert set(re.findall(r'"([^"]+)"', skipped)) == NOT_MIRRORED
    assert "syncSharedCodeHighlight();" in packager


def test_the_host_and_the_panel_script_agree_on_the_two_new_settings() -> None:
    host = WEBVIEW_TS.read_text(encoding="utf-8")
    panel = WEBVIEW_UI.read_text(encoding="utf-8")
    for attribute, constant in (
        ("data-code-highlight-js-url", "codeHighlightUri"),
        ("data-prism-components-url", "prismComponentsUri"),
    ):
        assert f'{attribute}="${{{constant}}}"' in host, attribute
        assert f"getAttribute('{attribute}')" in panel, attribute
        assert f"const {constant} = webview.asWebviewUri(" in host, constant
    assert 'src="${codeHighlightUri}"' not in host


PANEL_SETUP = r"""
const source = fs.readFileSync(config.webviewUi, 'utf8');
function slice(from, to) {
  const start = source.indexOf(from);
  const end = source.indexOf(to, start);
  if (start < 0 || end < 0) throw new Error('cannot find ' + from);
  return source.slice(start, end);
}
const code = slice('  function lazyScriptIsReady(', '  let noContentHourglassAnimation')
  + slice('  function prismIsReady(', '  let notifyCoreLoadPromise');
const make = new vm.Script(
  '(function (document, CSP_NONCE, PRISM_JS_URL, CODE_HIGHLIGHT_JS_URL, PRISM_COMPONENTS_URL) {\n'
  + 'let prismLoadPromise = null\n' + code + '\nreturn { ensurePrismLoaded }\n})',
  { filename: 'webview-ui.js' },
).runInContext(sandbox);
const panel = make(
  sandbox.document,
  config.nonce,
  'https://panel.test/ext/prism.min.js',
  'https://panel.test/ext/code-highlight.js',
  'https://panel.test/ext/prism-components',
);
"""


def run_panel(body: str, **browser: object) -> dict:
    return run_node(
        PANEL_SETUP + body,
        lazy=True,
        webviewUi=str(WEBVIEW_UI),
        nonce=NONCE,
        browser={"base": "/ext/", "root": str(PANEL), "requireNonce": NONCE, **browser},
    )


def names_of(requests: list[str]) -> list[str]:
    return [url.removeprefix("https://panel.test/ext/") for url in requests]


@needs_node
def test_the_panel_loads_prism_then_the_script_then_the_language_of_a_block() -> None:
    result = run_panel(
        f"""
        const ready = await panel.ensurePrismLoaded();
        Prism = sandbox.Prism;
        const element = block({PYTHON!r}, 'python');
        Prism.highlightElement(element);
        const before = colored(element);
        await settle();
        const again = await panel.ensurePrismLoaded();
        report({{
          ready, again, before, after: colored(element),
          requests, blocked, loadErrors,
          limit: Prism.plugins.aiiaCodeHighlight.maxChars,
        }});
        """
    )
    assert result["ready"] is True
    assert result["again"] is True
    assert names_of(result["requests"]) == [
        "prism.min.js",
        "code-highlight.js",
        "prism-components/prism-python.min.js",
    ]
    assert result["before"] is False
    assert result["after"] is True
    assert result["blocked"] == []
    assert result["loadErrors"] == []
    assert result["limit"] == MAX_CODE_CHARS


@needs_node
def test_the_panel_colors_a_block_in_every_language_it_ships() -> None:
    result = run_panel(
        f"""
        await panel.ensurePrismLoaded();
        Prism = sandbox.Prism;
        const blocks = Object.entries({json.dumps(SAMPLES)}).map(
          ([name, code]) => [name, block(code, name)],
        );
        blocks.forEach(([, element]) => Prism.highlightElement(element));
        await settle();
        report({{
          colored: Object.fromEntries(blocks.map(([name, element]) => [name, colored(element)])),
          blocked,
          loadErrors,
        }});
        """
    )
    assert result["colored"] == dict.fromkeys(SAMPLES, True)
    assert result["blocked"] == []
    assert result["loadErrors"] == []


@needs_node
def test_the_panel_leaves_a_block_over_the_limit_without_colors() -> None:
    result = run_panel(
        f"""
        await panel.ensurePrismLoaded();
        Prism = sandbox.Prism;
        const element = block('x = 1\\n'.repeat({MAX_CODE_CHARS}), 'python');
        Prism.highlightElement(element);
        await settle();
        report({{ colored: colored(element), requests: requests.length }});
        """
    )
    assert result == {"colored": False, "requests": 2}


@needs_node
@pytest.mark.parametrize(
    ("missing", "requests"),
    [
        ("prism.min.js", ["prism.min.js"]),
        ("code-highlight.js", ["prism.min.js", "code-highlight.js"]),
    ],
)
def test_the_panel_shows_no_colors_when_a_script_is_missing(
    missing: str, requests: list[str]
) -> None:
    result = run_panel(
        """
        const ready = await panel.ensurePrismLoaded();
        report({ ready, requests });
        """,
        failing=[missing],
    )
    assert result["ready"] is False
    assert names_of(result["requests"]) == requests


@needs_node
def test_a_script_without_the_nonce_is_refused_by_the_fake_webview() -> None:
    result = run_node(
        PANEL_SETUP
        + """
        const ready = await panel.ensurePrismLoaded();
        report({ ready, blocked });
        """,
        lazy=True,
        webviewUi=str(WEBVIEW_UI),
        nonce="",
        browser={"base": "/ext/", "root": str(PANEL), "requireNonce": NONCE},
    )
    assert result["ready"] is False
    assert names_of(result["blocked"]) == ["prism.min.js"]
