r"""Task tabs skip the countdown ring when ``auto_resubmit_timeout <= 0``.

Matches the VS Code panel: only active countdowns get a ring. Node vm tests call real
``createTaskTab()`` for off, default, null timeout, running, and completed tasks.

The Rust cutover removed the Python code that this file tested. Only the check of the VS Code panel stays. The other tests ran the removed page script. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import shutil
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


# ---------------------------------------------------------------------------
# the page and the panel agree on when a tab has a countdown
# ---------------------------------------------------------------------------


class TestThePanelDrawsItsTabCountdownUnderTheSameRule:
    def test_the_panel_only_draws_it_for_a_positive_timeout(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        match = re.search(
            r"if \(task\.auto_resubmit_timeout > 0\) \{\s*"
            r"const countdown = document\.createElement\('div'\)\s*"
            r"countdown\.className = 'task-tab-countdown'",
            source,
        )
        assert match, (
            "the panel's tab countdown must stay behind `auto_resubmit_timeout > 0`"
        )
