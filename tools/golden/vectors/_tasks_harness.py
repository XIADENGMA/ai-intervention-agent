"""Drive the Python `TaskQueue` from a script, with a clock that the recorder controls.

A script is a list of steps, each a dict with an `op`. The harness applies a step to a queue
that persists to a temp directory, then records what a caller can see: the value the call
returned, the events it sent, the tasks as the API shows them, the counts, the loop ledger and
every file in the data directory. The Rust replay runs the same script against its queue and
compares the same record.

A scenario says where the queue persists with `persist`: `file` (the default, `tasks.json` in
the temp directory), `none` (no path), `empty` (an empty path) or `blocked` (a path below a
regular file, so the directory cannot be made). The last three leave a queue in memory only.

The record of a scenario is `{"open": state, "steps": [{ret, events, state}]}`, and `open` also
says whether the queue persists. With `"digest": true` a step keeps a short SHA-256 digest of
its state instead of the state, and only the last step keeps the state itself. Random scripts
use that to stay small.

The clock is `FakeClock`. The queue reads wall time through `datetime.now` and monotonic time
through `time.monotonic`, and `Task` takes its default creation times from them when the
module is imported. The harness replaces all three names inside `task_queue`, subclasses
`Task` so that its default factories read the fake clock, and turns off the two threads that
the queue starts. It also turns `fsync` into a no-op, which only makes a recorder faster.

Steps (`task_id` is a string):

    add         task_id, prompt, options, defaults, timeout, explicit, placeholder, header,
                loop_id, objective, phase, criteria, iteration, images
    get         task_id
    activate    task_id
    complete    task_id, result
    remove      task_id
    extend      task_id, seconds, max_extends, min_seconds, max_seconds, typing_max_extends
    freeze      task_id
    update_timeout_all    seconds
    clear_completed, clear_all
    cleanup                age
    cleanup_throttled      age, throttle
    advance                seconds
    restart                a new queue on the same directory, which restores from the file
    write_file             name and text, or name and b64 for bytes
    delete_file            name
    observe                nothing, only the record

A `prompt` is a string, or `{"repeat": [unit, count]}` for a very large one.
"""

from __future__ import annotations

import base64
import copy
import hashlib
import json
import logging
import math
import os
import shutil
import sys
import tempfile
import types
from datetime import UTC, datetime, tzinfo
from pathlib import Path
from typing import Any, Self

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config

isolate_config()

from pydantic import Field  # noqa: E402

import ai_intervention_agent.task_queue as tq  # noqa: E402
from ai_intervention_agent.local_images import PromptImage  # noqa: E402
from ai_intervention_agent.runtime_constants import (  # noqa: E402
    AUTO_RESUBMIT_TIMEOUT_DEFAULT,
)

REAL_DATETIME = datetime
CLIP_ABOVE = 4000


class FakeClock:
    """Wall time and monotonic time that move together, only when `advance` is called."""

    def __init__(self) -> None:
        self.unix = 0.0
        self.mono = 0.0

    def reset(self, start: float) -> None:
        self.unix = start
        self.mono = 0.0

    def advance(self, seconds: float) -> None:
        self.unix += seconds
        self.mono += seconds


CLOCK = FakeClock()


class _FakeDatetime(REAL_DATETIME):
    @classmethod
    def now(cls, tz: tzinfo | None = None) -> Self:
        return cls.fromtimestamp(CLOCK.unix, tz)


class _ClockedTask(tq.Task):
    created_at: datetime = Field(
        default_factory=lambda: REAL_DATETIME.fromtimestamp(CLOCK.unix, UTC)
    )
    created_at_monotonic: float = Field(default_factory=lambda: CLOCK.mono)


def install() -> None:
    """Point the queue module at the fake clock. Safe to call twice."""
    logging.disable(logging.CRITICAL)
    os.fsync = lambda fd: None  # ty: ignore[invalid-assignment]
    tq.datetime = _FakeDatetime  # ty: ignore[invalid-assignment]
    tq.time = types.SimpleNamespace(  # ty: ignore[invalid-assignment]
        monotonic=lambda: CLOCK.mono, time=lambda: CLOCK.unix, sleep=lambda s: None
    )
    tq.Task = _ClockedTask  # ty: ignore[invalid-assignment]
    tq._ensure_lock_watchdog_started = lambda: None  # ty: ignore[invalid-assignment]
    tq.TaskQueue._cleanup_loop = lambda self: None


def clip(text: str) -> Any:
    """Long text as its length and both ends. A 10 MB prompt must not go into a vector."""
    if len(text) <= CLIP_ABOVE:
        return text
    return {"len": len(text), "head": text[:200], "tail": text[-200:]}


def expand_prompt(prompt: Any) -> str:
    if isinstance(prompt, dict):
        unit, count = prompt["repeat"]
        return unit * count
    return prompt


def render_task(task: Any) -> dict[str, Any]:
    deadline = task.get_deadline_monotonic()
    return {
        "task_id": task.task_id,
        "status": str(task.status),
        "prompt": clip(task.prompt),
        "created_at": task.created_at.isoformat(),
        "created_at_monotonic": task.created_at_monotonic,
        "auto_resubmit_timeout": task.auto_resubmit_timeout,
        "explicit": task.auto_resubmit_timeout_explicit,
        "remaining_time": task.get_remaining_time(now_monotonic=CLOCK.mono),
        "expired": task.is_expired(),
        "deadline_monotonic": deadline if math.isfinite(deadline) else None,
        "extends_used": task.extends_used,
        "typing_extends_used": task.typing_extends_used,
        "predefined_options": task.predefined_options,
        "predefined_options_defaults": task.predefined_options_defaults,
        "feedback_placeholder": task.feedback_placeholder,
        "header_label": task.header_label,
        "loop_id": task.loop_id,
        "loop_objective": task.loop_objective,
        "loop_phase": task.loop_phase,
        "success_criteria": task.success_criteria,
        "iteration_label": task.iteration_label,
        "completed_at": task.completed_at.isoformat() if task.completed_at else None,
        "result": task.result,
        "images": [
            None if image is None else [image.mime_type, len(image.data)]
            for image in task.prompt_images
        ],
    }


def render_files(directory: Path) -> dict[str, Any]:
    files: dict[str, Any] = {}
    for path in sorted(directory.iterdir(), key=lambda item: item.name):
        raw = path.read_bytes()
        try:
            files[path.name] = clip(raw.decode("utf-8"))
        except UnicodeDecodeError:
            files[path.name] = {"b64": base64.b64encode(raw).decode("ascii")}
    return files


def digest(state: dict[str, Any]) -> str:
    """The first 16 hex digits of the SHA-256 of the state. A vector can hold thousands."""
    text = json.dumps(state, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(text.encode("utf-8")).hexdigest()[:16]


class Run:
    """One queue on one temp directory, and the script steps applied to it."""

    def __init__(self, scenario: dict[str, Any]) -> None:
        install()
        CLOCK.reset(scenario["start"])
        self.max_tasks = scenario["max_tasks"]
        self.use_digest = scenario.get("digest", False)
        self.persist = scenario.get("persist", "file")
        self.directory = Path(tempfile.mkdtemp(prefix="aiia-tasks-"))
        for name, text in scenario.get("files", {}).items():
            (self.directory / name).write_text(text, encoding="utf-8")
        for name, b64 in scenario.get("files_b64", {}).items():
            (self.directory / name).write_bytes(base64.b64decode(b64))
        if self.persist == "blocked":
            (self.directory / "blocker").write_text(
                "a file in the way", encoding="utf-8"
            )
        self.events: list[dict[str, Any]] = []
        self.queue = self._open()

    def close(self) -> None:
        shutil.rmtree(self.directory, ignore_errors=True)

    def _persist_path(self) -> str | None:
        paths = {
            "file": str(self.directory / "tasks.json"),
            "none": None,
            "empty": "",
            "blocked": str(self.directory / "blocker" / "tasks.json"),
        }
        return paths[self.persist]

    def _open(self) -> Any:
        queue = tq.TaskQueue(
            max_tasks=self.max_tasks, persist_path=self._persist_path()
        )

        def on_change(task_id: str, old: Any, new: Any) -> None:
            self.events.append(
                {
                    "task_id": task_id,
                    "old_status": None if old is None else str(old),
                    "new_status": str(new),
                    "stats": queue.get_task_count(),
                }
            )

        queue.register_status_change_callback(on_change)
        return queue

    def state(self) -> dict[str, Any]:
        queue = self.queue
        tasks, stats = queue.get_all_tasks_with_stats()
        active = queue.get_active_task()
        first = queue.get_first_incomplete_task()
        return {
            "tasks": [render_task(task) for task in tasks],
            "stats": stats,
            "active": active.task_id if active else None,
            "first_incomplete": first.task_id if first else None,
            "has_tasks": queue.has_tasks(),
            "loops": queue.get_loops_snapshot(),
            "files": render_files(self.directory),
        }

    def step(self, op: dict[str, Any], *, last: bool) -> dict[str, Any]:
        self.events = []
        try:
            ret = self.apply(op)
        except Exception as error:
            ret = {"raised": type(error).__name__}
        record: dict[str, Any] = {"ret": ret, "events": self.events}
        state = self.state()
        if self.use_digest:
            record["digest"] = digest(state)
            if last:
                record["state"] = state
        else:
            record["state"] = state
        return record

    def apply(self, op: dict[str, Any]) -> Any:
        queue = self.queue
        kind = op["op"]
        if kind == "add":
            images = tuple(
                None
                if image is None
                else PromptImage(image["mime"], b"\x00" * image["size"])
                for image in op.get("images", [])
            )
            return queue.add_task(
                op["task_id"],
                expand_prompt(op.get("prompt", "")),
                predefined_options=copy.deepcopy(op.get("options")),
                auto_resubmit_timeout=op.get("timeout", AUTO_RESUBMIT_TIMEOUT_DEFAULT),
                predefined_options_defaults=copy.deepcopy(op.get("defaults")),
                feedback_placeholder=op.get("placeholder"),
                header_label=op.get("header"),
                auto_resubmit_timeout_explicit=op.get("explicit", False),
                loop_id=op.get("loop_id"),
                loop_objective=op.get("objective"),
                loop_phase=op.get("phase"),
                success_criteria=op.get("criteria"),
                iteration_label=op.get("iteration"),
                prompt_images=images,
            )
        if kind == "get":
            task = queue.get_task(op["task_id"])
            return None if task is None else render_task(task)
        if kind == "activate":
            return queue.set_active_task(op["task_id"])
        if kind == "complete":
            return queue.complete_task(op["task_id"], copy.deepcopy(op["result"]))
        if kind == "remove":
            return queue.remove_task(op["task_id"])
        if kind == "extend":
            ok, code, used, timeout = queue.extend_task_deadline(
                op["task_id"],
                op["seconds"],
                max_extends=op["max_extends"],
                min_seconds=op["min_seconds"],
                max_seconds=op["max_seconds"],
                typing_max_extends=op.get("typing_max_extends"),
            )
            return [ok, code, used, timeout]
        if kind == "freeze":
            ok, code, timeout = queue.freeze_task_deadline(op["task_id"])
            return [ok, code, timeout]
        if kind == "update_timeout_all":
            return queue.update_auto_resubmit_timeout_for_all(op["seconds"])
        if kind == "clear_completed":
            return queue.clear_completed_tasks()
        if kind == "clear_all":
            return queue.clear_all_tasks()
        if kind == "cleanup":
            return queue.cleanup_completed_tasks(age_seconds=op["age"])
        if kind == "cleanup_throttled":
            return queue.cleanup_completed_tasks_throttled(
                age_seconds=op["age"], throttle_seconds=op["throttle"]
            )
        if kind == "advance":
            CLOCK.advance(op["seconds"])
            return None
        if kind == "restart":
            self.queue = self._open()
            return None
        if kind == "write_file":
            path = self.directory / op["name"]
            if "b64" in op:
                path.write_bytes(base64.b64decode(op["b64"]))
            else:
                path.write_text(op["text"], encoding="utf-8")
            return None
        if kind == "delete_file":
            (self.directory / op["name"]).unlink(missing_ok=True)
            return None
        if kind == "observe":
            return None
        raise ValueError(f"unknown op {kind!r}")


def run_scenario(scenario: dict[str, Any]) -> dict[str, Any]:
    """The state right after the queue opens, which shows a restore, and one record per step."""
    run = Run(scenario)
    try:
        steps = scenario["steps"]
        return {
            "open": {**run.state(), "persisting": run.queue._persist_path is not None},
            "steps": [
                run.step(op, last=index == len(steps) - 1)
                for index, op in enumerate(steps)
            ],
        }
    finally:
        run.close()


def record(scenarios: list[dict[str, Any]]) -> list[dict[str, Any]]:
    return [
        {"name": scenario["name"], "input": scenario, "output": run_scenario(scenario)}
        for scenario in scenarios
    ]
