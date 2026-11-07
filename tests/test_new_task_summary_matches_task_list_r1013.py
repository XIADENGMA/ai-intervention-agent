"""R1013: a long question ends in an ellipsis in a notification, in every client.

``GET /api/tasks`` keeps the first 100 characters of every prompt (counted by code point) and says
nothing of the rest. The page reads a prompt of that length as "probably cut by the sender" and ends
the words of a new request in an ellipsis (R831); so does the push the server sends itself, with
``...``. The VS Code panel and the extension host used another number: they cut at 120 and added the
ellipsis only to words longer than that, which the list never delivers. A question of 300
characters reached the editor and the macOS desktop as its first 100, with nothing to say that more
had been asked. They now say a prompt as the page does; the behaviour, one table of prompts for the
three clients, is in ``packages/vscode/test/host-new-task-notification.test.js``.

What no client can see is the number the server cuts at, and nothing tied the three numbers in the
clients to it. This module pins it against the real route and pins that each client uses it:

A. the task list keeps 100 characters of a prompt, by code point: a shorter prompt whole, a longer
   one cut, a pair of surrogates not split;
B. the page, the panel and the host each say a prompt at the number of the task list.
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
