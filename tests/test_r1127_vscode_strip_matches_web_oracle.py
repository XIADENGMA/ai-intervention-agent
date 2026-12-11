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
    text = re.sub(
        r"\nif \(typeof module !== 'undefined' && module\.exports\) \{\n"
        r"  module\.exports = \{ stripMarkdown \}\n\}\n?\Z",
        "\n",
        text,
    )
    return text.strip() + "\n"


def _extract_notify_strip(source: str) -> str:
    start = source.index("var NOTIFICATION_MARKDOWN_FENCE")
    end = source.index("function truncateSummary")
    body = source[start:end].rstrip() + "\n"
    return body + "\nmodule.exports = { stripMarkdown }\n"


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
    assert "stripMarkdown(raw)" in host
    assert (
        'require("../strip-markdown.js")' in host
        or "require('../strip-markdown.js')" in host
    )
    assert "var plain = stripMarkdown(text)" in panel
    assert "NOTIFICATION_MARKDOWN_RULES" in panel


def test_shared_strip_matches_r1127_goldens() -> None:
    failures = _run_strip_against_goldens(_read(SHARED_JS))
    assert not failures, failures[0]


def test_panel_inline_strip_matches_r1127_goldens() -> None:
    failures = _run_strip_against_goldens(_extract_notify_strip(_read(NOTIFY_CORE_JS)))
    assert not failures, failures[0]


@pytest.mark.parametrize("path", [INC_JS, SHARED_JS, NOTIFY_CORE_JS, HOST_TS, GOLDENS])
def test_r1127_strip_paths_exist(path: Path) -> None:
    assert path.is_file(), path
