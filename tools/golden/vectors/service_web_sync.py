"""Record vectors for what a config change does to a running Web UI, and for `update_content`.

Three sets.

`changes`: `_emit_config_changed_to_sse_bus` called at the times of a script, on a fresh bus. A time
is a number of 1/1024 seconds after 1000, so that every sum and every difference is exact. The
case records which calls sent an event, the log lines of each call, and the ring of the bus at the
end.

`applies`: the callbacks of `web_ui_config_sync.py`, registered the way the Web UI registers them
(the `config_changed` event first, the countdown second) on a task queue and a single task that a
case sets up. Each step writes a new config file, opens it with a real `ConfigManager` and calls the
callbacks in order, as the manager does after a change. The case records the log lines of
registration, then for each step the countdown of every task, the countdown of the single task
and the log lines of the callbacks. The clock of the debounce moves ten seconds per step, so no
step is held back.

`updates`: `WebFeedbackUI.update_content` on the fields that it changes. The case records the
fields after each step and the log lines.

The dedupe window of the logger is emptied before each step, so that two equal lines are both
recorded. The window is the business of the logging code.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/service_web_sync.py
"""

from __future__ import annotations

import contextlib
import logging
import random
import shutil
import sys
import tempfile
import threading
from collections.abc import Generator
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from loguru import logger as _loguru  # noqa: E402

import ai_intervention_agent.web_ui as web_ui  # noqa: E402
from ai_intervention_agent import web_ui_config_sync as sync  # noqa: E402
from ai_intervention_agent.config_manager import ConfigManager  # noqa: E402
from ai_intervention_agent.task_queue import TaskQueue  # noqa: E402
from ai_intervention_agent.web_ui_routes import task as task_routes  # noqa: E402

# The library adds its own sink when it loads. Nothing in a recording should reach a terminal.
_loguru.remove()


class Capture(logging.Handler):
    """Keeps `[level, message]` for each record."""

    def __init__(self) -> None:
        super().__init__(logging.DEBUG)
        self.lines: list[list[str]] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.lines.append([record.levelname, record.getMessage()])


@contextlib.contextmanager
def capture(enhanced: Any) -> Generator[Capture]:
    """Collect what an `EnhancedLogger` writes, at every level."""
    handler = Capture()
    base = enhanced.logger
    level = base.level
    base.setLevel(logging.DEBUG)
    base.addHandler(handler)
    enhanced.deduplicator.cache.clear()
    try:
        yield handler
    finally:
        base.removeHandler(handler)
        base.setLevel(level)


def change_scripts() -> list[list[int]]:
    """Calls of the callback, each at a number of 1/1024 seconds after the base time."""
    window = 256  # a quarter of a second
    scripts = [
        [0],
        [0, 0],
        [0, 1],
        [0, 64],
        [0, 100],
        [0, window - 1],
        [0, window],
        [0, window + 1],
        [0, 100, 300],
        [0, 200, 400],
        [0, window, 2 * window],
        [0, window, 2 * window - 1],
        [0, window, 2 * window, 2 * window + 1],
        [0, 100, 200, 300, 400, 500, 600],
        [0, 255, 256, 511, 512, 767, 768],
        [0, 1024, 2048, 3072],
        [0, 10 * 1024],
        [5 * 1024, 5 * 1024 + 255, 5 * 1024 + 256],
    ]
    rng = random.Random(11)
    for _ in range(40):
        at = 0
        script = []
        for _ in range(rng.randint(2, 9)):
            script.append(at)
            at += rng.choice(
                [0, 1, 64, 100, window - 1, window, window + 1, 300, 600, 2000]
            )
        scripts.append(script)
    return scripts


def record_changes(ticks: list[int]) -> dict[str, Any]:
    bus = task_routes._SSEBus()
    now = {"seconds": 0.0}
    emitted = []
    logs = []
    with (
        mock.patch.object(sync, "_last_emit_monotonic", 0.0),
        mock.patch.object(
            sync, "time", SimpleNamespace(monotonic=lambda: now["seconds"])
        ),
        mock.patch.object(task_routes, "_sse_bus", bus),
    ):
        for tick in ticks:
            now["seconds"] = 1000.0 + tick / 1024
            before = len(bus.history_snapshot())
            with capture(sync.logger) as lines:
                sync._emit_config_changed_to_sse_bus()
            emitted.append(len(bus.history_snapshot()) > before)
            logs.append(lines.lines)
    ring = [
        [event_id, payload["type"], payload["_serialized"]]
        for event_id, payload in bus.history_snapshot()
    ]
    return {"input": ticks, "output": {"emitted": emitted, "logs": logs, "ring": ring}}


def config_text(
    port: int, countdown: Any = None, key: str = "frontend_countdown"
) -> str:
    """A config file. The port makes each text differ from the one before, and the countdown
    is the one thing that a case cares about. `None` leaves the `[feedback]` table out."""
    text = f"[web_ui]\nport = {port}\n"
    if countdown is not None:
        text += f"\n[feedback]\n{key} = {countdown}\n"
    return text


def apply_cases() -> list[dict[str, Any]]:
    def task(task_id: str, timeout: int, explicit: bool = False) -> dict[str, Any]:
        return {"id": task_id, "timeout": timeout, "explicit": explicit}

    def single(timeout: int, explicit: bool = False) -> dict[str, Any]:
        return {"timeout": timeout, "explicit": explicit}

    def case(
        queue: list[dict[str, Any]],
        one: dict[str, Any],
        initial: str,
        steps: list[str],
    ) -> dict[str, Any]:
        return {"queue": queue, "single": one, "initial": initial, "steps": steps}

    cases = [
        # No task, no change of the countdown: nothing to apply.
        case([], single(240), config_text(8000, 240), [config_text(8001, 240)]),
        # A new countdown reaches the tasks that took the default, not the one that was given.
        case(
            [task("a", 240), task("b", 90, explicit=True), task("c", 240)],
            single(240),
            config_text(8000, 240),
            [config_text(8001, 300)],
        ),
        # The single task is given its countdown by hand, and keeps it.
        case(
            [task("a", 240)],
            single(75, explicit=True),
            config_text(8000, 240),
            [config_text(8001, 300)],
        ),
        # A change of another key leaves a countdown that was set by hand alone, and a new value
        # of the countdown replaces it. The second step returns to a value seen before.
        case(
            [task("a", 77)],
            single(77),
            config_text(8000, 240),
            [
                config_text(8001, 240),
                config_text(8002, 100),
                config_text(8003, 100),
                config_text(8004, 240),
            ],
        ),
        # The value is held inside its range, and zero turns the countdown off.
        case(
            [task("a", 240), task("b", 0)],
            single(240),
            config_text(8000, 240),
            [
                config_text(8001, 5),
                config_text(8002, 99999),
                config_text(8003, 0),
                config_text(8004, 10),
                config_text(8005, 3600),
                config_text(8006, 3601),
            ],
        ),
        # A task that already has the new countdown is not counted as updated.
        case(
            [task("a", 100), task("b", 240)],
            single(100),
            config_text(8000, 240),
            [config_text(8001, 100)],
        ),
        # The older key counts when the new one is missing. A new key wins over the older one.
        case(
            [task("a", 240)],
            single(240),
            config_text(8000, 240, key="auto_resubmit_timeout"),
            [
                config_text(8001, 120, key="auto_resubmit_timeout"),
                "[web_ui]\nport = 8002\n\n[feedback]\nauto_resubmit_timeout = 50\nfrontend_countdown = 60\n",
            ],
        ),
        # A file without the table gives the built-in default.
        case(
            [task("a", 300)],
            single(300),
            config_text(8000, 300),
            [config_text(8001), config_text(8002, 300), config_text(8003)],
        ),
        # The baseline is the countdown at registration, whatever the tasks hold.
        case(
            [task("a", 500)],
            single(500),
            config_text(8000, 120),
            [config_text(8001, 120), config_text(8002, 121)],
        ),
        # A text that is not a number and a flag, which the manager turns into the default.
        case(
            [task("a", 240)],
            single(240),
            config_text(8000, 240),
            [
                config_text(8001, '"abc"'),
                config_text(8002, "true"),
                config_text(8003, '"150"'),
                config_text(8004, "-5"),
            ],
        ),
        # Many tasks, in the order that they were added.
        case(
            [task(f"t{n}", 240, explicit=n % 3 == 0) for n in range(8)],
            single(240),
            config_text(8000, 240),
            [config_text(8001, 400), config_text(8002, 500)],
        ),
    ]
    return cases


def record_apply(case: dict[str, Any]) -> dict[str, Any]:
    root = Path(tempfile.mkdtemp(prefix="aiia-sync-"))
    path = root / "config.toml"
    queue = TaskQueue(max_tasks=10, persist_path=None)
    managers: list[ConfigManager] = []
    now = {"seconds": 0.0}
    callbacks: list[Any] = []
    bus = task_routes._SSEBus()

    def load(text: str) -> None:
        path.write_text(text, encoding="utf-8")
        managers.append(ConfigManager(str(path)))

    # The manager that the callbacks read is the newest one. One object stands in for all of
    # them, so the callbacks registered once keep reading the file as it is now.
    manager = SimpleNamespace(
        register_config_change_callback=callbacks.append,
        get_section=lambda name: managers[-1].get_section(name),
    )
    one = SimpleNamespace(
        _single_task_timeout_explicit=case["single"]["explicit"],
        current_auto_resubmit_timeout=case["single"]["timeout"],
        _state_lock=threading.RLock(),
    )
    for item in case["queue"]:
        added = queue.add_task(
            item["id"],
            "prompt",
            auto_resubmit_timeout=item["timeout"],
            auto_resubmit_timeout_explicit=item["explicit"],
        )
        assert added, item

    def tasks() -> list[list[Any]]:
        return sorted(
            [
                [task.task_id, task.auto_resubmit_timeout]
                for task in queue.get_all_tasks()
            ]
        )

    steps = []
    registered: list[list[str]] = []
    before: dict[str, Any] = {}
    try:
        with contextlib.ExitStack() as stack:
            stack.enter_context(
                mock.patch.object(web_ui, "get_config", lambda: manager)
            )
            stack.enter_context(
                mock.patch.object(web_ui, "get_task_queue", lambda: queue)
            )
            stack.enter_context(
                mock.patch.object(web_ui, "_CURRENT_WEB_UI_INSTANCE", one)
            )
            stack.enter_context(
                mock.patch.object(
                    web_ui, "_FEEDBACK_TIMEOUT_CALLBACK_REGISTERED", False
                )
            )
            stack.enter_context(
                mock.patch.object(web_ui, "_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT", None)
            )
            stack.enter_context(
                mock.patch.object(
                    web_ui, "_CONFIG_CHANGED_SSE_CALLBACK_REGISTERED", False
                )
            )
            stack.enter_context(mock.patch.object(sync, "_last_emit_monotonic", 0.0))
            stack.enter_context(
                mock.patch.object(
                    sync, "time", SimpleNamespace(monotonic=lambda: now["seconds"])
                )
            )
            stack.enter_context(mock.patch.object(task_routes, "_sse_bus", bus))

            load(case["initial"])
            with capture(sync.logger) as logs:
                sync._ensure_config_changed_sse_callback_registered()
                sync._ensure_feedback_timeout_hot_reload_callback_registered()
            registered = logs.lines
            assert len(callbacks) == 2
            before = {"tasks": tasks(), "single": one.current_auto_resubmit_timeout}

            for number, text in enumerate(case["steps"], start=1):
                load(text)
                now["seconds"] = 1000.0 + 10 * number
                with capture(sync.logger) as logs:
                    for callback in callbacks:
                        callback()
                steps.append(
                    {
                        "tasks": tasks(),
                        "single": one.current_auto_resubmit_timeout,
                        "logs": logs.lines,
                    }
                )
    finally:
        for old in managers:
            old.shutdown()
        queue.stop_cleanup()
        shutil.rmtree(root, ignore_errors=True)
    return {
        "input": case,
        "output": {"registered": registered, "before": before, "steps": steps},
    }


def update_cases() -> list[dict[str, Any]]:
    def start(prompt: str, options: list[str]) -> dict[str, Any]:
        return {"prompt": prompt, "options": options}

    def step(
        prompt: str, options: list[str] | None = None, task_id: str | None = None
    ) -> dict[str, Any]:
        return {"prompt": prompt, "options": options, "task_id": task_id}

    long_prompt = "x" * 5000
    scripts: list[list[dict[str, Any]]] = [
        [step("hello")],
        [step("hello", ["a", "b"], "t-1")],
        [step("hello", ["a", "b"], "t-1"), step("")],
        [step("", None, None)],
        [step("", ["a"], "t")],
        [
            step("first", ["a"], "t1"),
            step("second", None, "t2"),
            step("third", [], None),
        ],
        [step("中文 😀", ["选项", "😀"], "任务-1")],
        [step("line\nbreak\ttab", [""], "")],
        [step(long_prompt, ["a|||b"], "a" * 300)],
        [step("p", None, ""), step("p", None, "")],
        [step("same", ["a"], "t"), step("same", ["a"], "t"), step("same", ["a"], "t")],
        [step(" ", None, None), step("\n", None, None)],
        [step("\U0001f600" * 3, None, "emoji")],
    ]
    cases = []
    for script in scripts:
        cases.append({"initial": start("old prompt", ["x", "y"]), "steps": script})
        cases.append({"initial": start("", []), "steps": script})
    return cases


def record_update(case: dict[str, Any]) -> dict[str, Any]:
    initial = case["initial"]
    ui = SimpleNamespace(
        current_prompt=initial["prompt"],
        current_options=list(initial["options"]),
        current_options_defaults=[True, False],
        current_task_id="old-id",
        has_content=bool(initial["prompt"]),
        current_auto_resubmit_timeout=99,
        feedback_result={"user_input": "kept"},
        _state_lock=threading.RLock(),
    )

    def fields() -> dict[str, Any]:
        return {
            "prompt": ui.current_prompt,
            "options": ui.current_options,
            "options_defaults": ui.current_options_defaults,
            "task_id": ui.current_task_id,
            "has_content": ui.has_content,
            "auto_resubmit_timeout": ui.current_auto_resubmit_timeout,
            "feedback_result": ui.feedback_result,
        }

    steps = []
    for item in case["steps"]:
        with capture(web_ui.logger) as logs:
            # The method only touches the fields that `ui` has, so a plain object stands in.
            update = cast("Any", web_ui.WebFeedbackUI.update_content)
            update(ui, item["prompt"], item["options"], item["task_id"])
        steps.append({"fields": fields(), "logs": logs.lines})
    return {"input": case, "output": steps}


def main() -> None:
    changes = [record_changes(ticks) for ticks in change_scripts()]
    applies = [record_apply(case) for case in apply_cases()]
    updates = [record_update(case) for case in update_cases()]
    write_vectors(
        "service_web_sync",
        {
            "about": "What a config change does to a running Web UI, and update_content.",
            "changes": changes,
            "applies": applies,
            "updates": updates,
        },
    )
    print(
        f"{len(changes)} changes, {len(applies)} applies, {len(updates)} updates",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
