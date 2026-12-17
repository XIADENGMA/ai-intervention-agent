"""R1127: VS Code host/panel strip Markdown the same way as the Web UI oracle.

The Web page ships ``strip_markdown.inc.js``. The extension keeps a CommonJS copy
(``packages/vscode/strip-markdown.js``) for the host, and an ES5 inline copy inside
``webview-notify-core.js`` for the panel. This file locks both to the oracle table.
"""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
INC_JS = (
    REPO_ROOT / "crates" / "aiia-ui" / "src" / "notifications" / "strip_markdown.inc.js"
)
SHARED_JS = REPO_ROOT / "packages" / "vscode" / "strip-markdown.js"
NOTIFY_CORE_JS = REPO_ROOT / "packages" / "vscode" / "webview-notify-core.js"
HOST_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"
PACKAGE_JSON = REPO_ROOT / "packages" / "vscode" / "package.json"
GOLDENS = REPO_ROOT / "crates" / "aiia-ui-core" / "tests" / "r1127_strip_markdown.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _normalize_oracle_source(text: str) -> str:
    """Drop packaging wrappers so CommonJS and ESM copies compare equal."""
    text = re.sub(r"^/\*\*.*?\*/\s*", "", text, count=1, flags=re.S)
    text = text.replace("export function stripMarkdown", "function stripMarkdown")
    text = re.sub(r"\A;\(function \(\) \{\n", "", text)
    text = re.sub(r"\n\}\)\(\)\n?\Z", "\n", text)
    text = re.sub(
        r"\nif \(typeof module !== 'undefined' && module\.exports\) \{\n"
        r"  module\.exports = \{ stripMarkdown \}\n\}\n?"
        r"(?:if \(typeof globalThis !== 'undefined'\) \{\n"
        r"  globalThis\.AIIA_stripMarkdown = stripMarkdown\n\}\n?)?\Z",
        "\n",
        text,
    )
    return text.strip() + "\n"


def _run_strip_against_goldens(module_source: str) -> list[str]:
    cases = json.loads(_read(GOLDENS))
    harness = r"""
const cases = __CASES__;
const module = { exports: {} };
(function (module, exports) {
__SOURCE__
})(module, module.exports);
const { stripMarkdown } = module.exports;
function collapse(text) {
  return String(text).replace(/\s+/g, ' ').trim();
}
const failures = [];
for (const c of cases) {
  const got = collapse(stripMarkdown(c.input));
  if (got !== c.expected) {
    failures.push(`${c.group}/${c.name}\n  got:  ${JSON.stringify(got)}\n  want: ${JSON.stringify(c.expected)}`);
  }
}
if (failures.length) {
  process.stderr.write(`${failures.length}/${cases.length} failed:\n${failures.join('\n')}\n`);
  process.exit(1);
}
process.stdout.write(`${cases.length} ok\n`);
"""
    script = harness.replace("__CASES__", json.dumps(cases, ensure_ascii=False))
    script = script.replace("__SOURCE__", module_source)
    proc = subprocess.run(
        ["node", "-e", script],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return [proc.stderr.strip() or proc.stdout.strip() or f"exit {proc.returncode}"]
    return []


_RUN_TWICE_IN_ONE_PAGE = r"""
const fs = require('node:fs');
const vm = require('node:vm');
const source = fs.readFileSync(0, 'utf8');
const page = vm.createContext({});
const errors = [];
for (let run = 1; run <= 2; run += 1) {
  try {
    new vm.Script(source, { filename: `run ${run}` }).runInContext(page);
  } catch (error) {
    errors.push(`run ${run}: ${error.message}`);
  }
}
process.stdout.write(JSON.stringify({
  errors,
  type: vm.runInContext('typeof AIIA_stripMarkdown', page),
  leaked: vm.runInContext('typeof NOTIFICATION_MARKDOWN_FENCE', page),
  plain: vm.runInContext("typeof AIIA_stripMarkdown === 'function' ? AIIA_stripMarkdown('**bold** and `code`') : ''", page),
}));
"""


def _run_twice_in_one_page(source: str) -> dict[str, object]:
    """Run ``source`` twice as a classic script in one global scope, as a page does with a script it loads twice."""
    proc = subprocess.run(
        ["node", "-e", _RUN_TWICE_IN_ONE_PAGE],
        cwd=REPO_ROOT,
        input=source,
        capture_output=True,
        text=True,
        check=False,
    )
    assert proc.returncode == 0, proc.stderr or proc.stdout
    result = json.loads(proc.stdout)
    assert isinstance(result, dict)
    return result


def test_the_panel_can_load_the_shared_strip_file_twice() -> None:
    """The <script> tag and the lazy loader of webview-ui.js can both load the file.

    The lazy loader asks only whether ``AIIA_stripMarkdown`` exists, so a task that arrives before the tag has run
    loads the file a second time. With a top-level ``const`` that run stops with "Identifier
    'NOTIFICATION_MARKDOWN_FENCE' has already been declared"; the page treats that as a fatal error, shows a toast
    and hides the task tabs.
    """
    result = _run_twice_in_one_page(_read(SHARED_JS))
    assert result["errors"] == []
    assert result["type"] == "function"
    assert result["leaked"] == "undefined"
    assert result["plain"] == "bold and code"


def test_a_script_with_a_top_level_const_fails_the_second_run_in_one_page() -> None:
    """The control of the test above: this is what it catches."""
    result = _run_twice_in_one_page(
        "const NOTIFICATION_MARKDOWN_FENCE = 1\nglobalThis.AIIA_stripMarkdown = (text) => text\n"
    )
    assert result["errors"] == [
        "run 2: Identifier 'NOTIFICATION_MARKDOWN_FENCE' has already been declared"
    ]


def test_vscode_shared_strip_source_matches_web_oracle() -> None:
    assert _normalize_oracle_source(_read(SHARED_JS)) == _normalize_oracle_source(
        _read(INC_JS)
    )


def test_sync_script_check_passes_at_tip() -> None:
    proc = subprocess.run(
        [
            "uv",
            "run",
            "--frozen",
            "python",
            "scripts/sync_vscode_strip_markdown.py",
            "--check",
        ],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert proc.returncode == 0, proc.stderr or proc.stdout


def test_vscode_package_ships_the_shared_strip_file() -> None:
    files = json.loads(_read(PACKAGE_JSON)).get("files", [])
    assert "strip-markdown.js" in files


def test_host_and_panel_call_strip_before_the_summary_cut() -> None:
    host = _read(HOST_TS)
    panel = _read(NOTIFY_CORE_JS)
    shared = _read(SHARED_JS)
    assert "stripMarkdown(raw)" in host
    assert (
        'require("../strip-markdown.js")' in host
        or "require('../strip-markdown.js')" in host
    )
    assert "var plain = stripMarkdown(text)" in panel
    assert "AIIA_stripMarkdown" in panel
    assert "NOTIFICATION_MARKDOWN_RULES" not in panel
    assert "globalThis.AIIA_stripMarkdown = stripMarkdown" in shared
    assert 'data-strip-markdown-js-url="${stripMarkdownUri}"' in host
    assert 'src="${stripMarkdownUri}"' in host


def test_shared_strip_matches_r1127_goldens() -> None:
    failures = _run_strip_against_goldens(_read(SHARED_JS))
    assert not failures, failures[0]


@pytest.mark.parametrize("path", [INC_JS, SHARED_JS, NOTIFY_CORE_JS, HOST_TS, GOLDENS])
def test_r1127_strip_paths_exist(path: Path) -> None:
    assert path.is_file(), path
