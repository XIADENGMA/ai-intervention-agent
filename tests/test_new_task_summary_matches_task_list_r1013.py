"""Every client shows a long new-task prompt with ellipsis at the same cut as ``GET /api/tasks``.

The list keeps 100 code points of each prompt. The page, VS Code panel, and host must use that length
for notifications (see ``packages/vscode/test/host-new-task-notification.test.js``).

A. API list: shorter prompts whole, longer cut, surrogates not split.
B. Page, panel, and host each truncate at the list length.

The Rust cutover removed the Python code that this file tested. Only the check that the panel and the host use the number of the task list stays. The cut of the prompt ran in the removed Python code and the removed page script. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PANEL_JS = REPO_ROOT / "packages" / "vscode" / "webview-notify-core.js"
HOST_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"


def _number(path: Path, pattern: str) -> int:
    found = re.search(pattern, path.read_text(encoding="utf-8"))
    assert found, f"{path.name}: {pattern!r} was not found"
    return int(found.group(1))


class TestEveryClientSaysAPromptAtThatNumber:
    def test_the_panel_and_the_host_use_the_number_of_the_task_list(self) -> None:
        # the task list keeps 100 code points of a prompt (the vector tasks_read_helpers holds it)
        kept = 100
        numbers = {
            "panel": _number(PANEL_JS, r"var NOTIFY_SUMMARY_MAX_LEN = (\d+)"),
            "host": _number(HOST_TS, r"const NEW_TASK_SUMMARY_MAX_CHARS = (\d+);"),
        }
        assert numbers == {"panel": kept, "host": kept}
