"""The VSIX packager must ship every path ``packages/vscode/package.json`` lists.

``package.json`` ``files`` is the marketplace/Open VSX contract. The local
``scripts/package_vscode_vsix.mjs`` includeList is what the release archive
actually copies. A new runtime file that lands in one list and not the other
is a silent install-time gap (R1127 ``strip-markdown.js``).
"""

from __future__ import annotations

import json
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
PACKAGE_JSON = REPO_ROOT / "packages" / "vscode" / "package.json"
PACKAGER = REPO_ROOT / "scripts" / "package_vscode_vsix.mjs"


def _include_list() -> set[str]:
    text = PACKAGER.read_text(encoding="utf-8")
    body = text.split("const includeList = [", 1)[1].split("];", 1)[0]
    return set(re.findall(r'"([^"]+)"', body))


def _package_entry_as_include(entry: str) -> str:
    if entry.startswith("dist/") or entry == "dist":
        return "dist"
    if "*" in entry:
        return entry.split("/", 1)[0]
    return entry


def test_every_package_json_files_entry_is_in_the_vsix_include_list() -> None:
    files = json.loads(PACKAGE_JSON.read_text(encoding="utf-8"))["files"]
    included = _include_list()
    missing = [
        entry for entry in files if _package_entry_as_include(entry) not in included
    ]
    assert not missing, (
        "package.json files[] not covered by package_vscode_vsix.mjs includeList: "
        + ", ".join(missing)
    )


def test_strip_markdown_is_named_in_both_ship_lists() -> None:
    files = json.loads(PACKAGE_JSON.read_text(encoding="utf-8"))["files"]
    assert "strip-markdown.js" in files
    assert "strip-markdown.js" in _include_list()
