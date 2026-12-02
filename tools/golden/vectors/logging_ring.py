"""Record vectors for `logging::ring`: the ring of recent WARNING and ERROR lines.

A scenario is a list of operations on the ring of `enhanced_logging.py`: `record`, `recent`,
`stats` and `clear`. The recorder runs it on the baseline with a fake `time.time()` and writes
what `recent` and `stats` returned. A `recent` with `"view": "messages"` keeps only the message
of each entry, which is enough where the question is which entries come back and in what order.
The cases cover the level filter and the level names, the redaction and the cut at 500
characters, the ring that holds 200 lines, every `limit` that `get_recent_logs` treats in its own
way, and the cutoff of the error count.
"""

from __future__ import annotations

import random
import sys
import time
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import enhanced_logging as el  # noqa: E402


def run(ops: list[dict[str, Any]]) -> list[Any]:
    """Run one scenario on the baseline and return what its `recent` and `stats` gave."""
    el.clear_recent_logs()
    now = [0.0]
    out: list[Any] = []
    with mock.patch.object(time, "time", lambda: now[0]):
        for op in ops:
            kind = op["op"]
            if kind == "record":
                now[0] = op["now"]
                el._record_to_ring(op["level"], op["name"], op["message"])
            elif kind == "recent":
                entries = el.get_recent_logs(op["limit"])
                if op["view"] == "messages":
                    out.append([entry["message"] for entry in entries])
                else:
                    out.append(entries)
            elif kind == "stats":
                out.append(list(el.get_recent_error_stats(op["cutoff"])))
            else:
                el.clear_recent_logs()
    el.clear_recent_logs()
    return out


scenarios: list[dict[str, Any]] = []


def add(name: str, ops: list[dict[str, Any]]) -> None:
    scenarios.append({"name": name, "ops": ops, "out": run(ops)})


def record(
    level: int, message: str, now: float = 1_700_000_000.0, name: str = "app.module"
) -> dict[str, Any]:
    return {
        "op": "record",
        "now": now,
        "level": level,
        "name": name,
        "message": message,
    }


def recent(limit: int | None, view: str = "entries") -> dict[str, Any]:
    return {"op": "recent", "limit": limit, "view": view}


def stats(cutoff: float) -> dict[str, Any]:
    return {"op": "stats", "cutoff": cutoff}


CLEAR = {"op": "clear"}

# The level filter, and the names of levels that Python has none for.
LEVELS = [-5, 0, 5, 9, 10, 19, 20, 29, 30, 31, 35, 39, 40, 41, 49, 50, 51, 60, 100]
add(
    "levels",
    [record(level, f"level {level}") for level in LEVELS] + [recent(None)],
)

# Redaction, line breaks that stay, and the cut at 500 characters.
add(
    "redaction",
    [
        record(30, "password=hunter22 at start"),
        record(40, "token sk-" + "a" * 30 + " leaked"),
        record(40, "https://user:pass@example.com/path"),
        record(30, "line one\nline two\r\nline three\x00end"),
        record(30, "line\nsk-" + "b" * 30),
        record(30, ""),
        recent(None),
    ],
)
for length in (1, 499, 500, 501, 502, 1000):
    add(
        f"cut at {length}",
        [
            record(30, "x" * length),
            record(30, "é" * length),
            record(30, "😀" * length),
            record(30, "e\u0301" * length),
            record(30, "中" * (length // 2) + "\n" * (length - length // 2)),
            recent(None),
        ],
    )
add(
    "cut inside a secret",
    [
        record(30, "y" * 480 + " sk-" + "c" * 40),
        record(30, "y" * 497 + "sk-" + "c" * 40),
        recent(None),
    ],
)

# Time stamps are whole seconds, cut toward zero.
add(
    "time stamps",
    [
        record(30, "a", now=1_700_000_000.0),
        record(30, "b", now=1_700_000_000.999),
        record(30, "c", now=1_700_000_001.5),
        record(30, "d", now=0.5),
        record(30, "e", now=0.0),
        record(30, "f", now=1e10 + 0.25),
        recent(None),
    ],
)

# The ring holds 200 lines, and `limit` has special values.
LIMITS = [None, 0, -1, 1, 2, 20, 21, 50, 51, 199, 200, 201, 10**9]
for count in (0, 1, 21, 51, 201, 250):
    add(
        f"limits with {count} lines",
        [
            record(30 + i % 20, f"line {i}", now=1_700_000_000.0 + i)
            for i in range(count)
        ]
        + [recent(limit, "messages") for limit in LIMITS],
    )
add(
    "the newest lines come back",
    [
        *[record(30, f"line {i}", now=1_700_000_000.0 + i) for i in range(230)],
        recent(3),
        recent(20),
    ],
)
add(
    "clear",
    [
        record(40, "a"),
        record(40, "b"),
        stats(0),
        CLEAR,
        recent(None),
        stats(0),
        record(30, "c"),
        recent(None),
    ],
)

# The error count: level at least ERROR, time not before the cutoff.
CUTOFFS = (-1, 0, 999, 1000, 1000.5, 1001, 1001.9, 1002, 1002.1, 3000, 1e12)
add(
    "error stats",
    [
        record(30, "warning", now=1000.0),
        record(40, "error", now=1000.0),
        record(40, "error later", now=1001.9),
        record(50, "critical", now=1002.0),
        record(35, "custom", now=2000.0),
        *[stats(cutoff) for cutoff in CUTOFFS],
    ],
)
add("error stats of an empty ring", [stats(0), stats(1e12), stats(-1e12)])

# Random scenarios.
rng = random.Random(51)
texts = [
    *tricky_strings(51, 40, 24),
    "password=hunter22",
    "sk-" + "d" * 30,
    "x" * 600,
    "ok",
]
names = ["app.module", "app", "ai_intervention_agent.web", "", "lib.sub.mod", "中文"]
for number in range(40):
    ops: list[dict[str, Any]] = []
    clock = 1_700_000_000.0
    for _ in range(rng.randint(1, 110)):
        clock += rng.choice([0, 0, 0.3, 1, 7, 100])
        pick = rng.random()
        if pick < 0.75:
            level = rng.choice([10, 20, 30, 30, 40, 40, 50, 35])
            ops.append(
                record(level, rng.choice(texts), now=clock, name=rng.choice(names))
            )
        elif pick < 0.85:
            ops.append(recent(rng.choice(LIMITS), "messages"))
        elif pick < 0.97:
            ops.append(stats(clock - rng.choice([0, 1, 5, 300, 10**6])))
        else:
            ops.append(CLEAR)
    ops.append(recent(4))
    add(f"random {number}", ops)

data = {
    "constants": {
        "maxlen": el._LOG_RING_MAXLEN,
        "message_maxlen": el._LOG_RING_MESSAGE_MAXLEN,
        "server_info_limit": el._LOG_RING_SERVER_INFO_LIMIT,
        "endpoint_default_limit": el._LOG_RING_ENDPOINT_DEFAULT_LIMIT,
    },
    "scenarios": scenarios,
}
write_vectors("logging_ring", data)
