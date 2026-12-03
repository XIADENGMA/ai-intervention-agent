"""Record the submit route with the `auto_resubmit` flag, for `tests/test_prompt_switching_r1099.py`.

Section D of that test posts a form to `POST /api/tasks/<id>/submit` and reads the result that
the queue stored. The countdown of the page and of the panel sends `auto_resubmit=1` with the
resubmit prompt. The route marks the stored result with `auto_resubmit: true` only when the flag
reads as true and the answer holds text and nothing else. The mark is how the MCP process
counts a round that nobody answered.

The scenario holds the 25 cases of that section, with the literals of the test: the six flags
that mark, the ten that do not, no flag, three texts that are blank, an answer with options, an
answer with an image, a text with line breaks, a flag in the query string, and a second answer to
a task that has one. `_tasks_write_play` plays it on `WebFeedbackUI` and records the status, the
body and the stored result after each request. `crates/ai-intervention-agent/tests/
gap_page_c_submit.rs` plays the same script on the router.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/gap_page_c_submit.py
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_write_play as play_module
from _tasks_write_steps import file, multipart_request
from _util import write_vectors

# The bytes of the test: the PNG signature and 64 zeros. The route reads the signature only.
PNG = b"\x89PNG\r\n\x1a\n" + bytes(64)

MARKING_FLAGS = ["1", "true", "True", " TRUE ", "yes", "on"]
PLAIN_FLAGS = ["0", "false", "no", "off", "", "  ", "maybe", "2", "tru", "enabled"]
BLANK_TEXTS = ["", " ", "\n\t "]


def add(task_id: str) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": "p"}


def submit(
    request_id: str,
    task_id: str,
    fields: list[tuple[str, str]],
    *,
    files: list[dict[str, Any]] | None = None,
    query: str = "",
) -> dict[str, Any]:
    return multipart_request(
        request_id,
        f"/api/tasks/{task_id}/submit{query}",
        fields=fields,
        files=files,
    )


def answer(
    text: str, options: str = "[]", flag: str | None = None
) -> list[tuple[str, str]]:
    fields = [("feedback_text", text), ("selected_options", options)]
    if flag is not None:
        fields.append(("auto_resubmit", flag))
    return fields


def flag_cases() -> dict[str, Any]:
    steps: list[dict[str, Any]] = []
    counter = 0

    def one(label: str, fields: list[tuple[str, str]], **extra: Any) -> None:
        nonlocal counter
        counter += 1
        task_id = f"task-{counter}"
        steps.append(add(task_id))
        steps.append(submit(label, task_id, fields, **extra))

    for flag in MARKING_FLAGS:
        one(f"the resubmit prompt alone, flag {flag!r}", answer("FIRST", flag=flag))
    for flag in PLAIN_FLAGS:
        one(f"the resubmit prompt alone, flag {flag!r}", answer("FIRST", flag=flag))
    one("no flag", answer("FIRST"))
    for text in BLANK_TEXTS:
        one(f"blank text {text!r}", answer(text, flag="1"))
    one("with an option", answer("FIRST", '["a"]', "1"))
    one(
        "with an image",
        answer("FIRST", flag="1"),
        files=[file("image_0", PNG, filename="shot.png")],
    )
    one("line breaks", answer("  FIRST\r\nline\n", flag="1"))
    one("flag in the query only", answer("FIRST"), query="?auto_resubmit=1")

    counter += 1
    task_id = f"task-{counter}"
    steps.append(add(task_id))
    steps.append(submit("first answer", task_id, answer("FIRST", flag="1")))
    steps.append(submit("second answer", task_id, answer("late")))
    return play_module.scenario("gap_page_c_submit_flags", steps, max_tasks=1000)


def main() -> None:
    ui = play_module.new_ui()
    scenario = flag_cases()
    data = {
        "python": sys.version.split()[0],
        "scenarios": [
            {
                "name": scenario["name"],
                "input": scenario,
                "output": play_module.play(ui, scenario),
            }
        ],
    }
    write_vectors("gap_page_c_submit", data)


if __name__ == "__main__":
    main()
