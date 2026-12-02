"""Record vectors for `logging::dedup`: `LogDeduplicator` driven by a fake monotonic clock.

A scenario is a list of steps, `{"advance": seconds}` or `{"log": message}`. The recorder runs
it against the baseline and writes, for every `log` step, `[should_log, info, cache size]`, and
at the end which messages the cache still holds. The cases cover the window edge, the lazy
sweep every 30 seconds, the sweep on a new line, and the eviction of the oldest quarter, where
equal times fall back to the order in which Python's dict stored the lines.
"""

from __future__ import annotations

import inspect
import random
import sys
import time
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent.enhanced_logging import LogDeduplicator  # noqa: E402

MESSAGES = [f"m{i}" for i in range(40)] + [
    "",
    "中文消息",
    "line\nbreak",
    "a" * 300,
    "repeat me",
]


def run(
    window: float, limit: int, start: float, steps: list[dict[str, Any]]
) -> dict[str, Any]:
    """Run one scenario on the baseline. The fake clock starts at `start`."""
    now = [start]
    with mock.patch.object(time, "monotonic", lambda: now[0]):
        dedup = LogDeduplicator(time_window=window, max_cache_size=limit)
        results = []
        universe: list[str] = []
        for step in steps:
            if "advance" in step:
                now[0] += step["advance"]
                continue
            message = step["log"]
            if message not in universe:
                universe.append(message)
            should, info = dedup.should_log(message)
            results.append([should, info, len(dedup.cache)])
        present = [hash(m) in dedup.cache for m in universe]
    return {"universe": universe, "results": results, "present": present}


scenarios: list[dict[str, Any]] = []


def add(
    name: str, steps: list[dict[str, Any]], window=5.0, limit=1000, start=1000.0
) -> None:
    scenarios.append(
        {
            "name": name,
            "window": window,
            "limit": limit,
            "start": start,
            "steps": steps,
            "out": run(window, limit, start, steps),
        }
    )


def log(message: str) -> dict[str, Any]:
    return {"log": message}


def advance(seconds: float) -> dict[str, Any]:
    return {"advance": seconds}


# The window edge: a line is a repeat while the gap to the last sighting is at most the window,
# and every repeat moves the sighting forward.
add("same line at once", [log("a"), log("a"), log("a")])
add(
    "window edge",
    [
        log("a"),
        advance(5.0),
        log("a"),
        advance(5.0),
        log("a"),
        advance(5.0001),
        log("a"),
    ],
)
add(
    "sliding window",
    [log("a"), advance(3), log("a"), advance(3), log("a"), advance(3), log("a")],
)
add(
    "count restarts after the window",
    [
        log("a"),
        log("a"),
        log("a"),
        advance(6),
        log("a"),
        log("a"),
        advance(6),
        log("a"),
    ],
)
add("different lines", [log("a"), log("b"), log("a"), log("c"), log("b"), log("c")])
add("empty and long lines", [log(""), log(""), log("x" * 5000), log("x" * 5000)])
add(
    "other window",
    [log("a"), advance(0.4), log("a"), advance(0.6), log("a")],
    window=0.5,
)
add("zero window", [log("a"), log("a"), advance(0.001), log("a")], window=0.0)

# The first call and the sweep every 30 seconds, from clocks that start low and high.
for start in (0.0, 3.0, 29.9, 30.0, 31.0, 1000.0, 123456.789):
    add(
        f"first sweep from {start}",
        [
            log("a"),
            log("b"),
            advance(4),
            log("c"),
            advance(2),
            log("d"),
            advance(26),
            log("e"),
            advance(31),
            log("a"),
            log("a"),
        ],
        start=start,
    )
add(
    "sweep every 30 seconds",
    [
        log("a"),
        advance(10),
        log("b"),
        advance(10),
        log("c"),
        advance(9.9),
        log("a"),
        advance(0.1),
        log("d"),
        advance(0.1),
        log("e"),
        advance(30),
        log("f"),
    ],
    start=0.0,
)
add(
    "sweep on a new line after the window",
    [log("a"), log("b"), advance(5.1), log("c"), advance(1), log("d")],
    start=0.0,
)
add(
    "old line seen again before any sweep",
    [log("a"), advance(5.5), log("b"), log("a")],
    start=100.0,
)

# Over the limit: the oldest quarter goes. Equal times keep the order of first storing.
for limit in (1, 2, 3, 4, 5, 7, 8, 13):
    add(
        f"fill past {limit} at one instant",
        [log(f"m{i}") for i in range(limit + 6)],
        limit=limit,
    )
    add(
        f"fill past {limit} one tick apart",
        [step for i in range(limit + 6) for step in (log(f"m{i}"), advance(0.25))],
        limit=limit,
    )
    add(
        f"fill past {limit} with repeats that refresh",
        [
            *[log(f"m{i}") for i in range(limit)],
            advance(1),
            log("m0"),
            log("m1"),
            advance(1),
            *[log(f"n{i}") for i in range(limit)],
        ],
        limit=limit,
    )
add(
    "evict then store again",
    [
        *[log(f"m{i}") for i in range(10)],
        advance(1),
        *[log(f"m{i}") for i in range(10)],
        *[log(f"k{i}") for i in range(10)],
    ],
    limit=8,
)
add(
    "past the real limit",
    [step for i in range(1100) for step in (log(f"line {i}"), advance(0.001))],
)

# Random scenarios.
rng = random.Random(1056)
GAPS = [0, 0, 0, 0.001, 0.5, 1, 2.5, 4.9, 5, 5.1, 10, 29.9, 30, 31, 100]
for number in range(500):
    limit = rng.choice([1, 2, 3, 4, 5, 6, 8, 13, 50, 1000])
    window = rng.choice([5.0, 5.0, 5.0, 1.0, 0.0, 12.5])
    start = rng.choice([0.0, 1000.0, 29.0, 31.0])
    universe_size = rng.choice([3, 6, 12, 25, 45])
    universe = rng.sample(MESSAGES, universe_size)
    steps: list[dict[str, Any]] = []
    for _ in range(rng.randint(5, 120)):
        if rng.random() < 0.3:
            steps.append(advance(rng.choice(GAPS)))
        else:
            steps.append(log(rng.choice(universe)))
    add(f"random {number}", steps, window=window, limit=limit, start=start)

signature = inspect.signature(LogDeduplicator.__init__).parameters
data = {
    "constants": {
        "time_window": signature["time_window"].default,
        "max_cache_size": signature["max_cache_size"].default,
        "lazy_cleanup_interval": LogDeduplicator._LAZY_CLEANUP_INTERVAL_SECONDS,
    },
    "scenarios": scenarios,
}
write_vectors("logging_dedup", data)
