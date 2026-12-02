"""Record vectors for `bark_retract.py`: the push id and the retraction ledger.

The ledger is a state machine. The cases are scripts of operations (`begin`, `finish`,
`retract`, `advance`) over a few task ids and targets, run with a clock that only the script
moves. Some scripts use small limits so that eviction happens often. The module constants are
patched for those runs. Others use the real limits and run past them.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import random

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import bark_retract as br  # noqa: E402

TARGETS = [
    ["https://api.day.app/push", "key-a"],
    ["https://api.day.app/push", "key-b"],
    ["http://127.0.0.1:8080/push", "key-a"],
]


class FakeClock:
    def __init__(self) -> None:
        self.now = 0.0

    def __call__(self) -> float:
        return self.now


def target(index: int) -> br.Target:
    url, key = TARGETS[index]
    return br.Target(url, key)


def dump(targets) -> list[list[str]]:
    return [[t.url, t.device_key] for t in targets]


def run(script: list[list], limits: dict | None) -> list:
    """Run a script on a fresh ledger. Each operation gives one output entry."""
    saved = (br.SENT_MAX, br.ENDED_MAX, br.ENDED_TTL_S)
    if limits:
        br.SENT_MAX = limits["sent_max"]
        br.ENDED_MAX = limits["ended_max"]
        br.ENDED_TTL_S = limits["ended_ttl_s"]
    try:
        clock = FakeClock()
        ledger = br.RetractionLedger(clock=clock)
        out: list = []
        for op in script:
            kind = op[0]
            if kind == "begin":
                out.append(ledger.begin(op[1], target(op[2])))
            elif kind == "finish":
                out.append(dump(ledger.finish(op[1], target(op[2]), reached=op[3])))
            elif kind == "retract":
                out.append(dump(ledger.retract(op[1])))
            elif kind == "advance":
                clock.now += op[1]
                out.append(None)
            else:
                raise SystemExit(f"unknown operation {op!r}")
        return out
    finally:
        br.SENT_MAX, br.ENDED_MAX, br.ENDED_TTL_S = saved


def random_script(rng: random.Random, length: int, tasks: int) -> list[list]:
    ids = [f"t{n}" for n in range(tasks)]
    script: list[list] = []
    for _ in range(length):
        roll = rng.random()
        task = rng.choice(ids)
        if roll < 0.32:
            script.append(["begin", task, rng.randrange(len(TARGETS))])
        elif roll < 0.62:
            script.append(
                ["finish", task, rng.randrange(len(TARGETS)), rng.random() < 0.6]
            )
        elif roll < 0.82:
            script.append(["retract", task])
        else:
            script.append(["advance", rng.choice([0.25, 0.5, 1.0, 2.0, 4.0])])
    return script


def case(script: list[list], limits: dict | None = None) -> dict:
    return {
        "limits": limits,
        "script": script,
        "out": run(script, limits),
    }


rng = random.Random(20260512)
cases = []

# Hand-written scenarios, one per rule in the module's documentation.
cases += [
    # A push, then the answer, and the delete goes out at once.
    case([["begin", "a", 0], ["finish", "a", 0, True], ["retract", "a"]]),
    # The task ends while the push is in flight: the sender gets the delete after it returns.
    case([["begin", "a", 0], ["retract", "a"], ["finish", "a", 0, True]]),
    # The same, with a push whose outcome is not known (still reached) and one that failed.
    case([["begin", "a", 0], ["retract", "a"], ["finish", "a", 0, False]]),
    # A send after the end is refused, also for a task that never pushed.
    case([["retract", "a"], ["begin", "a", 0], ["begin", "a", 1]]),
    # Overlapping sends: the last one to return hands over the delete.
    case(
        [
            ["begin", "a", 0],
            ["begin", "a", 1],
            ["retract", "a"],
            ["finish", "a", 0, True],
            ["finish", "a", 1, True],
            ["retract", "a"],
        ]
    ),
    # Config changed mid-task: each reached target is deleted, in the order first used.
    case(
        [
            ["begin", "a", 2],
            ["finish", "a", 2, True],
            ["begin", "a", 0],
            ["finish", "a", 0, True],
            ["begin", "a", 1],
            ["finish", "a", 1, False],
            ["retract", "a"],
        ]
    ),
    # Retract twice hands the delete over once.
    case(
        [
            ["begin", "a", 0],
            ["finish", "a", 0, True],
            ["retract", "a"],
            ["retract", "a"],
        ]
    ),
    # A finish without a begin, and a finish after the entry was taken.
    case([["finish", "a", 0, True], ["finish", "a", 0, True]]),
    # More finishes than begins do not go below zero.
    case(
        [
            ["begin", "a", 0],
            ["finish", "a", 0, True],
            ["finish", "a", 0, True],
            ["retract", "a"],
        ]
    ),
    # A finish that names a target that begin did not.
    case([["begin", "a", 0], ["finish", "a", 1, True], ["retract", "a"]]),
    case([["begin", "a", 0], ["retract", "a"], ["finish", "a", 1, True]]),
    # The ended memory ages out after ENDED_TTL_S.
    case(
        [
            ["retract", "a"],
            ["advance", 599.75],
            ["begin", "a", 0],
            ["advance", 0.25],
            ["begin", "a", 0],
            ["advance", 600.0],
            ["begin", "a", 0],
        ]
    ),
    # Retract again refreshes the age.
    case(
        [
            ["retract", "a"],
            ["advance", 500.0],
            ["retract", "a"],
            ["advance", 500.0],
            ["begin", "a", 0],
        ]
    ),
]

# Past the real limits: 300 tasks in flight, the oldest 44 are forgotten.
many: list[list] = [["begin", f"t{n}", 0] for n in range(300)]
many += [["finish", f"t{n}", 0, True] for n in range(300)]
many += [["retract", f"t{n}"] for n in range(300)]
cases.append(case(many))
# 600 ended tasks: the first 88 are forgotten, so they can be sent again.
ended: list[list] = [["retract", f"t{n}"] for n in range(600)]
ended += [["begin", f"t{n}", 0] for n in range(0, 600, 7)]
cases.append(case(ended))
# A task that is used again is not the oldest any more.
touch: list[list] = [["begin", f"t{n}", 0] for n in range(256)]
touch += [["finish", "t0", 0, True], ["begin", "t0", 0], ["begin", "new", 0]]
touch += [["retract", "t0"], ["retract", "t1"], ["retract", "new"]]
cases.append(case(touch))

# Random interleavings under small limits, where eviction is the usual case.
for _ in range(500):
    limits = {
        "sent_max": rng.randint(1, 4),
        "ended_max": rng.randint(1, 5),
        "ended_ttl_s": rng.choice([0.5, 1.0, 3.0, 8.0, 600.0]),
    }
    cases.append(
        case(random_script(rng, rng.randint(10, 60), rng.randint(2, 7)), limits)
    )
# Random interleavings under the real limits.
for _ in range(80):
    cases.append(case(random_script(rng, rng.randint(10, 60), rng.randint(2, 5))))

data = {
    "targets": TARGETS,
    "cases": cases,
    "push_ids": [
        {"in": text, "out": br.push_id(text)}
        for text in [
            "",
            "task-1",
            "A" * 500,
            "\u4e2d\u6587\u4efb\u52a1",
            "\U0001f600",
            "a\x00b",
            *tricky_strings(7, 200),
        ]
    ],
    "constants": {
        "PUSH_ID_PREFIX": br.PUSH_ID_PREFIX,
        "PUSH_ID_DIGITS": br.PUSH_ID_DIGITS,
        "SENT_MAX": br.SENT_MAX,
        "ENDED_MAX": br.ENDED_MAX,
        "ENDED_TTL_S": br.ENDED_TTL_S,
    },
}

write_vectors("notify_retract", data)
