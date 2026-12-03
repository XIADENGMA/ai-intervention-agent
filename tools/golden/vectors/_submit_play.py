"""Play scripts on the submit routes and record what comes back, status changes included.

`_tasks_write_play.play` records, after each request, the status, the headers that matter, the
body, the tasks, the active task and the single-task page. The two submit routes also have a duty
that none of those shows: an answer that the queue takes tells its listeners once, and an answer
that the queue refuses tells nobody. This player adds `events`, the status changes that the
request caused, as `[task_id, old_status, new_status]`. A queue step in between does not count.

A request step may name a task in `remove_when_read`. The task is removed the moment the handler
first reads the body, which is what a cleanup does while a slow client is still sending. The step
needs a body.

`crates/ai-intervention-agent/tests/submit_support/mod.rs` plays the same scripts on the Rust
router.
"""

from __future__ import annotations

import io
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_harness as harness
import _tasks_write_play as base
from _tasks_write_steps import render_body

scenario = base.scenario
new_ui = base.new_ui


class BodyThatRunsAHookWhenFirstRead(io.BytesIO):
    """A request body as the handler sees it: nothing is received until the form is read."""

    def __init__(self, data: bytes, hook: Callable[[], object]) -> None:
        super().__init__(data)
        self._hook: Callable[[], object] | None = hook

    def _fire(self) -> None:
        hook, self._hook = self._hook, None
        if hook is not None:
            hook()

    def read(self, size: int | None = -1) -> bytes:
        self._fire()
        return super().read(size)

    def read1(self, size: int | None = -1) -> bytes:
        self._fire()
        return super().read1(size)

    def readinto(self, buffer: Any) -> int:
        self._fire()
        return super().readinto(buffer)

    def readline(self, size: int | None = -1) -> bytes:
        self._fire()
        return super().readline(size)


def events_of(run: Any) -> list[list[Any]]:
    return [
        [event["task_id"], event["old_status"], event["new_status"]]
        for event in run.events
    ]


def play(ui: Any, script: dict[str, Any]) -> list[dict[str, Any]]:
    run = harness.Run(script)
    base.task_routes.get_task_queue = lambda: run.queue  # ty: ignore[invalid-assignment]
    base.feedback_routes.get_task_queue = lambda: run.queue  # ty: ignore[invalid-assignment]
    base.set_page(ui, script.get("page", {}))
    ui.limiter.enabled = False
    ui.limiter._buckets.clear()
    client = ui.app.test_client()
    shown = base.Shown()
    answers = []
    try:
        for step in script["steps"]:
            if step["op"] != "request":
                outcome = run.apply(step)
                if step["op"] in ("add", "activate", "complete", "remove"):
                    assert outcome, f"{script['name']}: {step} was refused"
                continue
            overrides = (
                {"CONTENT_LENGTH": str(step["length"])} if "length" in step else None
            )
            body = render_body(step.get("body", []))
            run.events = []
            if "remove_when_read" in step:
                doomed = step["remove_when_read"]
                response = client.open(
                    step["path"],
                    method=step["method"],
                    headers=step.get("headers"),
                    input_stream=BodyThatRunsAHookWhenFirstRead(
                        body, lambda doomed=doomed: run.queue.remove_task(doomed)
                    ),
                    content_length=len(body),
                    base_url=base.BASE_URL,
                )
            else:
                response = client.open(
                    step["path"],
                    method=step["method"],
                    headers=step.get("headers"),
                    data=body or None,
                    base_url=base.BASE_URL,
                    environ_overrides=overrides,
                )
            answer = {
                "id": step["id"],
                "status": response.status_code,
                "headers": {
                    name: base.header_value(name, response.headers[name])
                    for name in base.KEPT_HEADERS
                    if name in response.headers
                },
                "body": base.body_of(response),
                **shown.of(run, step),
                "events": events_of(run),
                "active": (
                    None
                    if run.queue.get_active_task() is None
                    else run.queue.get_active_task().task_id
                ),
                "page": base.render_page(ui),
            }
            answers.append(base.shrink(base.scrub(answer)))
    finally:
        run.close()
    return answers


def vectors(ui: Any, scripts: list[dict[str, Any]]) -> dict[str, Any]:
    """The record of a vector file: each script with the answers of Python."""
    return {
        "python": sys.version.split()[0],
        "scenarios": [
            {"name": item["name"], "input": item, "output": play(ui, item)}
            for item in scripts
        ],
    }
