"""Every client shows a long new-task prompt with ellipsis at the same cut as ``GET /api/tasks``.

The list keeps 100 code points of each prompt. The page, VS Code panel, and host must use that length
for notifications (see ``packages/vscode/test/host-new-task-notification.test.js``).

A. API list: shorter prompts whole, longer cut, surrogates not split.
B. Page, panel, and host each truncate at the list length.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PAGE_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-manager.js"
)
PANEL_JS = REPO_ROOT / "packages" / "vscode" / "webview-notify-core.js"
HOST_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"

EMOJI = "\U0001f600"


@pytest.fixture(scope="module")
def client() -> Any:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="r1013 base", task_id="r1013-base", port=19613)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


def _listed_prompt(client: Any, prompt: str) -> str:
    from ai_intervention_agent.task_queue_singleton import get_task_queue

    queue = get_task_queue()
    queue.clear_all_tasks()
    queue.add_task(task_id="r1013-task", prompt=prompt, auto_resubmit_timeout=240)
    try:
        body = client.get("/api/tasks").get_json()
    finally:
        queue.clear_all_tasks()
    [task] = [item for item in body["tasks"] if item["task_id"] == "r1013-task"]
    return str(task["prompt"])


class TestTheTaskListKeepsAHundredCharacters:
    @pytest.mark.parametrize(
        ("prompt", "listed_length"),
        [
            ("x", 1),
            ("x" * 99, 99),
            ("x" * 100, 100),
            ("x" * 101, 100),
            ("x" * 300, 100),
            (EMOJI * 100, 100),
            (EMOJI * 101, 100),
            ("\u786e" * 150, 100),
        ],
        ids=[
            "1",
            "99",
            "100",
            "101",
            "300",
            "100-emoji",
            "101-emoji",
            "150-chinese",
        ],
    )
    def test_the_prompt_is_cut_at_a_hundred_code_points(
        self, client: Any, prompt: str, listed_length: int
    ) -> None:
        listed = _listed_prompt(client, prompt)
        assert len(listed) == listed_length
        assert prompt.startswith(listed)

    def test_a_surrogate_pair_is_not_split(self, client: Any) -> None:
        listed = _listed_prompt(client, EMOJI * 101)
        assert listed == EMOJI * 100
        listed.encode("utf-8")  # a lone surrogate would raise


def _number(path: Path, pattern: str) -> int:
    found = re.search(pattern, path.read_text(encoding="utf-8"))
    assert found, f"{path.name}: {pattern!r} was not found"
    return int(found.group(1))


class TestEveryClientSaysAPromptAtThatNumber:
    def test_the_page_the_panel_and_the_host_use_the_number_of_the_task_list(
        self, client: Any
    ) -> None:
        kept = len(_listed_prompt(client, "x" * 1000))
        numbers = {
            "page": _number(
                PAGE_JS, r"static summarizeNewTask\(raw\) \{\s*const maxChars = (\d+)"
            ),
            "panel": _number(PANEL_JS, r"var NOTIFY_SUMMARY_MAX_LEN = (\d+)"),
            "host": _number(HOST_TS, r"const NEW_TASK_SUMMARY_MAX_CHARS = (\d+);"),
        }
        assert numbers == {"page": kept, "panel": kept, "host": kept}
