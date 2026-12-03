"""Dots in an upload file name are not path traversal.

Only ``/`` and ``\\`` escape the upload folder. A ``..`` substring falsely blocked names like
``a..b.png``. Names that are only dots stay invalid. Tests cover the Python validator, page
``ValidationUtils`` (source and minified), and the submit route.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_UI = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


# --------------------------------------------------------------------------- the webview


def extract_function(source: str, marker: str) -> str:
    start = source.find(marker)
    assert start != -1, f"no {marker!r} in the webview script"
    depth = 0
    for index in range(source.index("{", start), len(source)):
        depth += {"{": 1, "}": -1}.get(source[index], 0)
        if depth == 0:
            return source[start : index + 1]
    raise AssertionError(f"{marker!r} is not closed")


@needs_node
class TestTheWebview:
    def test_it_sends_the_dots_of_a_name_as_they_are(self) -> None:
        function = extract_function(
            WEBVIEW_UI.read_text(encoding="utf-8"), "function sanitizeFileName("
        )
        script = function + (
            "\nprocess.stdout.write(JSON.stringify("
            "['a..b.png', 'report..final.png', 'x..'].map(sanitizeFileName)));"
        )
        proc = subprocess.run(
            ["node", "-e", script],
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
        )
        assert proc.returncode == 0, f"node: {proc.stderr!r}"
        assert json.loads(proc.stdout) == ["a..b.png", "report..final.png", "x.."]
