"""Record vectors for the name of the snapshot file, from `task_queue_singleton.py`.

A Web UI process names its snapshot after its port: `tasks.json`, or `tasks-<port>.json` once
`bind_task_queue_to_port` accepted a port. Only a plain integer from 1 to 65535 is a port. The
recorder also reads the size that `get_task_queue` gives the queue.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import ai_intervention_agent.task_queue as task_queue  # noqa: E402
from ai_intervention_agent import task_queue_singleton as singleton  # noqa: E402

PORTS: list[Any] = [
    1,
    80,
    443,
    5173,
    8080,
    8081,
    32767,
    32768,
    65534,
    65535,
    0,
    65536,
    65537,
    -1,
    -65535,
    100000,
    2**31,
    2**40,
    True,
    False,
    "80",
    "",
    80.0,
    80.5,
    None,
    [80],
    {"port": 80},
]


def bind(port: Any) -> dict[str, Any]:
    singleton._bound_port = None
    singleton._global_task_queue = None
    bound = singleton.bind_task_queue_to_port(port)
    return {"port": port, "bound": bound, "name": singleton._snapshot_path().name}


def queue_settings() -> dict[str, Any]:
    seen: dict[str, Any] = {}

    class Capture:
        def __init__(self, **kwargs: Any) -> None:
            seen.update(kwargs)

    original = task_queue.TaskQueue
    task_queue.TaskQueue = Capture  # ty: ignore[invalid-assignment]
    singleton._bound_port = None
    singleton._global_task_queue = None
    try:
        singleton.get_task_queue()
    finally:
        task_queue.TaskQueue = original
        singleton._global_task_queue = None
    return {"max_tasks": seen["max_tasks"], "name": Path(seen["persist_path"]).name}


def main() -> None:
    data: dict[str, Any] = {"python": sys.version.split()[0]}
    data["bind"] = [bind(port) for port in PORTS]
    data["queue"] = queue_settings()
    write_vectors("tasks_snapshot_path", data)


if __name__ == "__main__":
    main()
