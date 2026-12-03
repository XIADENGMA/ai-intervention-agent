"""Play scripts on the write routes of the Flask app and record what comes back.

A scenario is a script on a queue and a page. A queue step is a step of `_tasks_harness`
(`add`, `activate`, `complete`, `remove`, `advance`). A `request` step comes from
`_tasks_write_steps` and goes to the `WebFeedbackUI` app. After each request the record holds the
status, the headers that matter, the body, the tasks, the active task and the single-task page.

Scenario keys, besides those of `_tasks_harness`:

    page                  the page before the first step: prompt, options, task_id, timeout, feedback
    frontend_countdown    the default countdown of the configuration, when it is not the built-in one
    limiter               true to keep the rate limiter on. The default is off, so no request counts.

A request step may name the tasks to show with `watch`, a list of task ids. Without it the record
holds the tasks that changed since the last request (see `Shown`).

The module patches three clocks: the queue, `web_ui_routes/task.py` and the rate limiter. They all
read `_tasks_harness.CLOCK`, so a body holds the same numbers on every run and a rate-limit window
moves only when a step advances the clock.

`scrub` hides the random part of a stored file name, and `shrink` cuts a long text to its length,
its two ends and a digest. The Rust replay applies both to what it records.

`crates/ai-intervention-agent/tests/tasks_write_support/mod.rs` plays the same scripts on the Rust
router.
"""

from __future__ import annotations

import base64
import hashlib
import re
import sys
import types
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_harness as harness
from _tasks_write_steps import render_body

from ai_intervention_agent import web_ui, web_ui_rate_limiter
from ai_intervention_agent.runtime_constants import AUTO_RESUBMIT_TIMEOUT_DEFAULT
from ai_intervention_agent.web_ui_routes import feedback as feedback_routes
from ai_intervention_agent.web_ui_routes import task as task_routes

START = 1_700_000_000.25
PORT = 8081
BASE_URL = f"http://127.0.0.1:{PORT}"
KEPT_HEADERS = ("content-type", "allow", "retry-after")
LIMIT_HEADERS = ("x-ratelimit-limit", "x-ratelimit-remaining", "x-ratelimit-reset")
SHRINK_ABOVE = 4000
REAL_GET_CONFIG = web_ui.get_config
STORED_NAME = re.compile(r"[0-9a-f]{32}(\.[a-z0-9]+)")


class _Countdown:
    """The one part of the configuration that the routes read: the default countdown."""

    def __init__(self, seconds: int) -> None:
        self.seconds = seconds

    def get_section(self, name: str) -> dict[str, Any]:
        return {"frontend_countdown": self.seconds} if name == "feedback" else {}


def install(ui: Any) -> None:
    harness.install()
    clock = types.SimpleNamespace(
        time=lambda: harness.CLOCK.unix,
        monotonic=lambda: harness.CLOCK.mono,
        sleep=lambda seconds: None,
    )
    task_routes.time = clock  # ty: ignore[invalid-assignment]
    task_routes._dt = harness._FakeDatetime  # ty: ignore[invalid-assignment]
    web_ui_rate_limiter.time = clock  # ty: ignore[invalid-assignment]
    ui.app.config["PROPAGATE_EXCEPTIONS"] = False


def set_page(ui: Any, page: dict[str, Any]) -> None:
    """The fields of `WebFeedbackUI.__init__`, from the arguments it would get."""
    prompt = page.get("prompt", "")
    ui.feedback_result = page.get("feedback")
    ui.current_prompt = prompt
    ui.current_options = list(page.get("options", []))
    ui.current_options_defaults = []
    ui.current_task_id = page.get("task_id")
    ui.current_auto_resubmit_timeout = page.get(
        "timeout", AUTO_RESUBMIT_TIMEOUT_DEFAULT
    )
    ui._single_task_timeout_explicit = False
    ui.has_content = bool(prompt)
    ui.initial_empty = not bool(prompt)


def render_page(ui: Any) -> dict[str, Any]:
    return {
        "prompt": ui.current_prompt,
        "options": ui.current_options,
        "defaults": ui.current_options_defaults,
        "task_id": ui.current_task_id,
        "timeout": ui.current_auto_resubmit_timeout,
        "explicit": ui._single_task_timeout_explicit,
        "has_content": ui.has_content,
        "initial_empty": ui.initial_empty,
        "feedback": ui.feedback_result,
    }


def scrub(value: Any) -> Any:
    """The stored name of an uploaded file is a random identifier and its extension."""
    if isinstance(value, str):
        return STORED_NAME.sub(r"<id>\1", value)
    if isinstance(value, list):
        return [scrub(item) for item in value]
    if isinstance(value, dict):
        return {key: scrub(item) for key, item in value.items()}
    return value


def shrink(value: Any) -> Any:
    """A text over `SHRINK_ABOVE` characters as its length, its first and last 200 characters and
    the first 16 hex digits of its SHA-256."""
    if isinstance(value, str):
        if len(value) <= SHRINK_ABOVE:
            return value
        digest = hashlib.sha256(value.encode("utf-8", "surrogatepass")).hexdigest()
        return {
            "len": len(value),
            "head": value[:200],
            "tail": value[-200:],
            "sha": digest[:16],
        }
    if isinstance(value, list):
        return [shrink(item) for item in value]
    if isinstance(value, dict):
        return {key: shrink(item) for key, item in value.items()}
    return value


def body_of(response: Any) -> Any:
    raw = response.get_data()
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        return {"b64": base64.b64encode(raw).decode("ascii")}


def header_value(name: str, value: str) -> str:
    """Flask lists the allowed methods in set order, which changes from one process to the next."""
    if name == "allow":
        return ", ".join(sorted(part.strip() for part in value.split(",")))
    return value


class Shown:
    """What the record says about the tasks after a request.

    A step with `watch` shows those tasks, each as the rendered task or `None`. Any other step
    shows what changed since the last request: `changed` holds `[id, task]` for every task that is
    new or different, sorted by id, and `removed` holds the ids that are gone. The queue steps in
    between count, so the first request shows the tasks the scenario started with.
    """

    def __init__(self) -> None:
        self.last: dict[str, Any] = {}

    def of(self, run: Any, step: dict[str, Any]) -> dict[str, Any]:
        queue = run.queue
        if "watch" in step:
            out = []
            for task_id in step["watch"]:
                task = queue.get_task(task_id)
                out.append(None if task is None else harness.render_task(task))
            return {"tasks": out}
        tasks, _ = queue.get_all_tasks_with_stats()
        now = {task.task_id: harness.render_task(task) for task in tasks}
        changed = [
            [key, now[key]] for key in sorted(now) if self.last.get(key) != now[key]
        ]
        removed = sorted(set(self.last) - set(now))
        self.last = now
        return {"changed": changed, "removed": removed}


def play(ui: Any, scenario: dict[str, Any]) -> list[dict[str, Any]]:
    run = harness.Run(scenario)
    task_routes.get_task_queue = lambda: run.queue  # ty: ignore[invalid-assignment]
    feedback_routes.get_task_queue = lambda: run.queue  # ty: ignore[invalid-assignment]
    set_page(ui, scenario.get("page", {}))
    limiter = bool(scenario.get("limiter"))
    ui.limiter.enabled = limiter
    ui.limiter._buckets.clear()
    countdown = scenario.get("frontend_countdown")
    web_ui.get_config = (  # ty: ignore[invalid-assignment]
        REAL_GET_CONFIG if countdown is None else (lambda: _Countdown(countdown))
    )
    kept = KEPT_HEADERS + (LIMIT_HEADERS if limiter else ())
    client = ui.app.test_client()
    shown = Shown()
    answers = []
    try:
        for step in scenario["steps"]:
            if step["op"] != "request":
                outcome = run.apply(step)
                if step["op"] in ("add", "activate", "complete", "remove"):
                    assert outcome, f"{scenario['name']}: {step} was refused"
                continue
            overrides = (
                {"CONTENT_LENGTH": str(step["length"])} if "length" in step else None
            )
            body = render_body(step.get("body", []))
            response = client.open(
                step["path"],
                method=step["method"],
                headers=step.get("headers"),
                data=body or None,
                base_url=BASE_URL,
                environ_overrides=overrides,
            )
            answer = {
                "id": step["id"],
                "status": response.status_code,
                "headers": {
                    name: header_value(name, response.headers[name])
                    for name in kept
                    if name in response.headers
                },
                "body": body_of(response),
                **shown.of(run, step),
                "active": (
                    None
                    if run.queue.get_active_task() is None
                    else run.queue.get_active_task().task_id
                ),
                "page": render_page(ui),
            }
            answers.append(shrink(scrub(answer)))
    finally:
        run.close()
        web_ui.get_config = REAL_GET_CONFIG
    return answers


def scenario(name: str, steps: list[dict[str, Any]], **fields: Any) -> dict[str, Any]:
    return {
        "name": name,
        "start": START,
        "max_tasks": 10,
        "steps": steps,
        **fields,
    }


def new_ui() -> Any:
    ui = web_ui.WebFeedbackUI(prompt="", task_id=None, port=PORT)
    ui.app.config["TESTING"] = False
    install(ui)
    return ui
