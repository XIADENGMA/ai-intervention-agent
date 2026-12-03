"""Record the SSE bus figures that three Python tests read: the latency ring and the violation count.

`tests/test_sse_emit_to_deliver_latency_r134.py` records readings of the time between `emit` and
the moment a stream hands the frame to a client, and reads the median and the 95th percentile.
`tests/test_sse_schema_violation_metric_r207.py` emits events that break their schema on buses of
each schema mode and reads the counter, in the statistics and in the Prometheus text.

A latency case is a list of readings in nanoseconds. The record holds `_compute_latency_snapshot()`
and the `latency_ms` of `stats_snapshot()`. A violation case is a mode text and a list of events
to emit. The record holds the mode and the count of the snapshot and the lines of the Prometheus
text that name `aiia_sse_schema_violation_total`.
"""

from __future__ import annotations

import os
import random
import sys
from pathlib import Path
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import logging  # noqa: E402

from ai_intervention_agent.web_ui_routes import system as system_module  # noqa: E402
from ai_intervention_agent.web_ui_routes import task as task_module  # noqa: E402

METRIC = "aiia_sse_schema_violation_total"
ENV_VAR = task_module._SSE_SCHEMA_VALIDATE_ENV_VAR
MAXLEN = task_module._SSEBus._LATENCY_SAMPLES_MAXLEN
MS = 1_000_000


def new_bus(mode: str | None = None) -> Any:
    """`_make_bus_with_env` of the r207 test: a bus whose mode comes from the variable."""
    env = {} if mode is None else {ENV_VAR: mode}
    with patch.dict("os.environ", env, clear=False):
        if mode is None:
            os.environ.pop(ENV_VAR, None)
        return task_module._SSEBus()


def latency_case(readings: list[int]) -> dict[str, Any]:
    bus = new_bus()
    for reading in readings:
        bus.record_emit_to_deliver_latency_ns(reading)
    return {
        "readings": readings,
        "snapshot": bus._compute_latency_snapshot(),
        "stats": bus.stats_snapshot()["latency_ms"],
    }


def latency_cases() -> list[dict[str, Any]]:
    rng = random.Random(134)
    named: list[list[int]] = [
        [],
        [MS],
        [-1],
        [-1, -1_000_000],
        [0],
        [5 * MS],
        [5_123_456],
        [ms * MS for ms in range(1, 101)],
        [ms * MS for ms in range(1, 21)],
        [ms * MS for ms in range(1, 21)] + [500 * MS],
        [i + 1 for i in range(MAXLEN + 50)],
        [(i + 1) * MS for i in range(MAXLEN + 50)],
        [(i + 1) * MS for i in range(MAXLEN)],
        [(i + 1) * MS for i in range(MAXLEN - 1)],
        [(i + 1) * MS for i in range(MAXLEN + 1)],
        [(i + 1) * MS for i in range(3 * MAXLEN)],
    ]
    for count in range(1, 9):
        named.append([rng.randint(0, 50) * MS for _ in range(count)])
    for count in (19, 20, 21, 39, 40, 41, 99, 100, 101):
        named.append([(count - i) * MS + i for i in range(count)])
    cases = [latency_case(readings) for readings in named]
    for _ in range(300):
        size = rng.choice([0, 1, 2, 3, 5, 10, 20, 50, 100, 511, 512, 513, 700])
        readings = [
            rng.choice(
                [
                    rng.randint(-5 * MS, 0),
                    rng.randint(0, 999),
                    rng.randint(0, 10 * MS),
                    rng.randint(0, 3_000 * MS),
                    rng.randint(0, 10**12),
                    5_005 * 1_000,
                    2_675 * 1_000,
                    1_005 * 1_000,
                ]
            )
            for _ in range(size)
        ]
        cases.append(latency_case(readings))
    return cases


def emit_stamp() -> dict[str, Any]:
    """`emit` writes the monotonic time into the payload that the history keeps."""
    bus = new_bus()
    bus.emit("task_changed", {"task_id": "t-r134"})
    history = bus.history_snapshot()
    _event_id, payload = history[0]
    stamp = payload["_emit_ts_ns"]
    return {
        "history": len(history),
        "has_stamp": isinstance(stamp, int) and not isinstance(stamp, bool),
        "positive": stamp > 0,
        "after_one_emit": bus.stats_snapshot(),
        "fresh": new_bus().stats_snapshot(),
    }


def violation_case(mode: str | None, emits: list[tuple[str, Any]]) -> dict[str, Any]:
    bus = new_bus(mode)
    task_module.logger.deduplicator.cache.clear()
    logging.disable(logging.CRITICAL)
    try:
        for event_type, data in emits:
            bus.emit(event_type, data)
    finally:
        logging.disable(logging.NOTSET)
    with patch.object(task_module, "_sse_bus", bus):
        text = system_module._render_prometheus_metrics()
    snapshot = bus.stats_snapshot()
    return {
        "mode": mode,
        "emits": [[event_type, data] for event_type, data in emits],
        "validate_mode": snapshot["schema_validate_mode"],
        "total": snapshot["schema_violation_total"],
        "lines": [line for line in text.splitlines() if METRIC in line],
    }


def violation_cases() -> list[dict[str, Any]]:
    broken = ("task_changed", {})
    cases = [
        violation_case("off", []),
        violation_case("off", [("totally_unknown_type", {"bogus": 1})] * 50),
        violation_case("warn", []),
        violation_case("warn", [broken] * 7),
        violation_case("strict", []),
        violation_case("strict", [broken] * 3),
        violation_case(None, [broken] * 2),
    ]
    for mode in ("warn", "strict"):
        for count in (0, 1, 5):
            cases.append(violation_case(mode, [broken] * count))
    for mode in ("off", "warn", "strict", " WaRn ", "bogus", ""):
        cases.append(
            violation_case(
                mode,
                [
                    ("task_changed", {"task_id": "t1"}),
                    ("task_changed", {}),
                    ("config_changed", {}),
                    ("totally_unknown_type", {"bogus": 1}),
                    ("log_level_changed", {"old_level": "INFO"}),
                ],
            )
        )
    return cases


def main() -> None:
    write_vectors(
        "tasks_gap_sse",
        {
            "latency": latency_cases(),
            "emit_stamp": emit_stamp(),
            "violations": violation_cases(),
        },
    )


if __name__ == "__main__":
    main()
