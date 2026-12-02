"""Record the wire shapes that the page reads: the task list, one task, extend, and SSE payloads.

The recorder runs the real Flask routes of the oracle through a test client, so a body is what a
browser would get. Four values change from one run to the next: `created_at`, `server_time`,
`deadline` and `remaining_time`. The recorder replaces them with fixed values of the same type,
so that two runs write the same bytes. The Rust test parses each body into the page types and
writes it back, and the two must agree key for key.
"""

from __future__ import annotations

import json
import logging
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent.task_queue_singleton import get_task_queue  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes.task import (  # noqa: E402
    _format_sse_gap_warning_payload,
    _format_sse_heartbeat_payload,
    _on_task_status_change,
    _sse_bus,
)

logging.disable(logging.CRITICAL)

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
FIXED_CREATED_AT = "2026-01-02T03:04:05.678901+00:00"
FIXED_SERVER_TIME = 1700000000.5


def normalise_task(task: dict[str, Any]) -> dict[str, Any]:
    """Pin the clock-dependent fields of one task body and keep their types."""
    if "created_at" in task:
        task["created_at"] = FIXED_CREATED_AT
    if task.get("status") != "completed" and task.get("auto_resubmit_timeout", 0) > 0:
        task["remaining_time"] = task["auto_resubmit_timeout"]
    if "deadline" in task:
        task["deadline"] = FIXED_SERVER_TIME + task["remaining_time"]
    return task


def normalise_body(body: dict[str, Any]) -> dict[str, Any]:
    if "server_time" in body:
        body["server_time"] = FIXED_SERVER_TIME
    if isinstance(body.get("tasks"), list):
        for task in body["tasks"]:
            normalise_task(task)
    if isinstance(body.get("task"), dict):
        normalise_task(body["task"])
    if "new_remaining_time" in body:
        body["new_remaining_time"] = body["new_auto_resubmit_timeout"]
    return body


def answer(response: Any) -> dict[str, Any]:
    return {"status": response.status_code, "body": normalise_body(response.get_json())}


def drain_sse(subscription: Any) -> list[dict[str, str]]:
    """What a subscriber would write to the stream, as event name and data text."""
    events = []
    while True:
        try:
            item = subscription.get_nowait()
        except Exception:
            return events
        text = item.get("_serialized")
        if text is None:
            text = json.dumps(item["data"], ensure_ascii=False)
        events.append({"event": item["type"], "data": text})


def main() -> None:
    ui = WebFeedbackUI(
        prompt="wire", task_id="wire-initial", auto_resubmit_timeout=0, port=19987
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    object.__setattr__(ui, "shutdown_server", lambda: None)
    client = ui.app.test_client()

    queue = get_task_queue()
    queue.clear_all_tasks()
    queue.register_status_change_callback(_on_task_status_change)
    subscription = _sse_bus.subscribe()

    queue.add_task(
        "wire-open",
        "Pick one, then say why.\n\n" + "x" * 150,
        predefined_options=["Keep", "Change"],
        predefined_options_defaults=[False, True],
        auto_resubmit_timeout=240,
        feedback_placeholder="Say why",
        header_label="Review",
        loop_id="loop-1",
        loop_objective="Ship it",
        loop_phase="review",
        success_criteria="All tests pass",
        iteration_label="3/5",
    )
    queue.add_task("wire-queued", "Second question", auto_resubmit_timeout=60)
    queue.add_task("wire-frozen", "No countdown", auto_resubmit_timeout=0)
    queue.add_task("wire-done", "Already answered", auto_resubmit_timeout=120)
    queue.set_active_task("wire-done")
    queue.complete_task(
        "wire-done",
        {"user_input": "ok", "selected_options": ["Keep"], "images": []},
    )
    drain_sse(subscription)

    listing = answer(client.get("/api/tasks", environ_base=LOOPBACK))
    details = {
        task_id: answer(client.get(f"/api/tasks/{task_id}", environ_base=LOOPBACK))
        for task_id in ["wire-open", "wire-queued", "wire-frozen", "wire-done"]
    }
    missing = answer(client.get("/api/tasks/nope", environ_base=LOOPBACK))
    drain_sse(subscription)

    def extend(task_id: str, body: Any) -> dict[str, Any]:
        response = client.post(
            f"/api/tasks/{task_id}/extend", json=body, environ_base=LOOPBACK
        )
        return {"request": body, **answer(response)}

    extends = [
        extend("wire-open", {"seconds": 60, "reason": "typing"}),
        extend("wire-open", {"seconds": 30}),
        extend("wire-open", {"seconds": 5, "reason": "manual"}),
        extend("wire-open", {"seconds": "x", "reason": "manual"}),
        extend("wire-open", {"seconds": 60, "reason": "other"}),
        extend("nope", {"seconds": 60, "reason": "manual"}),
    ]
    for _ in range(4):
        extends.append(extend("wire-open", {"seconds": 60, "reason": "manual"}))
    events = drain_sse(subscription)
    queue.add_task("wire-late", "Late question", auto_resubmit_timeout=30)
    queue.remove_task("wire-late")
    events.extend(drain_sse(subscription))

    sse = [
        *events,
        {"event": "heartbeat", "data": _format_sse_heartbeat_payload(1700000000)},
        {"event": "heartbeat", "data": _format_sse_heartbeat_payload("bad")},
        {"event": "gap_warning", "data": _format_sse_gap_warning_payload(41)},
    ]
    _sse_bus.emit(
        "config_changed",
        {
            "reason": "config_file_modified",
            "hint": "The config file changed. Refresh the page to see the latest content.",
        },
    )
    sse.extend(drain_sse(subscription))

    write_vectors(
        "ui_wire",
        {
            "list": listing,
            "details": details,
            "missing": missing,
            "extends": extends,
            "sse": sse,
        },
    )


if __name__ == "__main__":
    main()
