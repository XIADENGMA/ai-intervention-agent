"""Record the numbers of the task cleanup: the loop period and age, and the call defaults.

`TaskQueue._cleanup_loop` waits on an event for a number of seconds and then calls
`cleanup_completed_tasks` with an age. Both numbers sit in the body of the loop, so the recorder
runs the real loop with a stand-in event and a spy. The defaults of the cleanup calls and of the
constructor come from their signatures.
"""

from __future__ import annotations

import inspect
import logging
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import ai_intervention_agent.task_queue as tq  # noqa: E402

ROUNDS = 3


class StopAfter:
    """Stands in for the stop event. `wait` times out `ROUNDS` times and then reports a stop."""

    def __init__(self) -> None:
        self.timeouts: list[Any] = []

    def wait(self, timeout: float | None = None) -> bool:
        self.timeouts.append(timeout)
        return len(self.timeouts) > ROUNDS


def run_loop() -> dict[str, Any]:
    ages: list[Any] = []
    stop = StopAfter()

    def spy(age_seconds: Any = None) -> int:
        ages.append(age_seconds)
        return 0

    queue = tq.TaskQueue.__new__(tq.TaskQueue)
    queue._stop_cleanup = stop  # ty: ignore[invalid-assignment]
    queue.cleanup_completed_tasks = spy
    queue._cleanup_loop()
    return {"wait_timeouts": stop.timeouts, "ages": ages}


def default_of(function: Any, name: str) -> Any:
    return inspect.signature(function).parameters[name].default


def defaults() -> dict[str, Any]:
    return {
        "max_tasks": default_of(tq.TaskQueue.__init__, "max_tasks"),
        "cleanup_age_seconds": default_of(
            tq.TaskQueue.cleanup_completed_tasks, "age_seconds"
        ),
        "throttled_age_seconds": default_of(
            tq.TaskQueue.cleanup_completed_tasks_throttled, "age_seconds"
        ),
        "throttle_seconds": default_of(
            tq.TaskQueue.cleanup_completed_tasks_throttled, "throttle_seconds"
        ),
    }


def main() -> None:
    logging.disable(logging.CRITICAL)
    data: dict[str, Any] = {"python": sys.version.split()[0]}
    data["loop"] = run_loop()
    data["defaults"] = defaults()
    write_vectors("tasks_cleanup_loop", data)


if __name__ == "__main__":
    main()
