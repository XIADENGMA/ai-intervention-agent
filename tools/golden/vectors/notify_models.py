"""Record vectors for `notification_models.py`: the enums and the event's retry-counter rules.

`retry_count` and `max_retries` pass through `int()` and a clamp on construction and on every
assignment. The cases cover each kind of value that `int()` takes or refuses.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import random
from collections.abc import Callable
from enum import Enum
from typing import Any

from _util import isolate_config, padded, write_vectors

isolate_config()

from ai_intervention_agent.notification_models import (  # noqa: E402
    NotificationEvent,
    NotificationPriority,
    NotificationTrigger,
    NotificationType,
)

DIGIT_SETS = [
    "0123456789",
    "\u0660\u0661\u0662\u0663\u0664\u0665\u0666\u0667\u0668\u0669",
    "\u06f0\u06f1\u06f2\u06f3\u06f4\u06f5\u06f6\u06f7\u06f8\u06f9",
    "\uff10\uff11\uff12\uff13\uff14\uff15\uff16\uff17\uff18\uff19",
    "\U0001d7ce\U0001d7cf\U0001d7d0\U0001d7d1\U0001d7d2\U0001d7d3\U0001d7d4\U0001d7d5",
]

SCALARS: list = [
    None,
    True,
    False,
    0,
    1,
    -1,
    2,
    3,
    10,
    99,
    100,
    101,
    1000,
    -100,
    2**31,
    2**53,
    2**62,
    2**63 - 1,
    2**63,
    2**64 - 1,
    0.0,
    -0.0,
    0.5,
    -0.5,
    1.0,
    3.7,
    -3.7,
    99.99,
    100.5,
    1e10,
    1e300,
    -1e300,
    [],
    [1],
    {},
    {"a": 1},
    "",
    " ",
    "0",
    "1",
    "3",
    "100",
    "101",
    "-1",
    "+5",
    "++5",
    "+-5",
    "- 5",
    "1.5",
    "1e3",
    "0x10",
    "0b1",
    "007",
    "1_000",
    "1__0",
    "_1",
    "1_",
    "+_1",
    "5_0",
    "NaN",
    "inf",
    "True",
    "\t42\n",
    "\x0b7\x0c",
    "\x1c7",
    "7\x1f",
    "\x857",
    "7\xa0",
    "\u30007\u3000",
    "\u200b7",
    "7\u200b",
    "\u0e51\u0e52",
    "\u00b2",
    "\u2467",
    "5\x00",
    "9" * 4300,
    "9" * 4301,
    "0" * 4300,
    "0" * 4301 + "5",
    "-" + "9" * 4300,
    "-" + "9" * 4301,
    "1_" * 2000 + "1",
    "1_" * 2200 + "1",
    "99999999999999999999999999",
    "-99999999999999999999999999",
    "9223372036854775807",
    "9223372036854775808",
    "-9223372036854775808",
    "-9223372036854775809",
]


def structured_ints(rng: random.Random, count: int) -> list[str]:
    """Integers as text, in the layouts that `int()` takes and refuses."""
    out = []
    for _ in range(count):
        digits = rng.choice(DIGIT_SETS)
        run = "".join(rng.choice(digits) for _ in range(rng.randint(0, 4)))
        if rng.random() < 0.3 and len(run) > 1:
            cut = rng.randint(1, len(run) - 1)
            run = run[:cut] + rng.choice(["_", "_", "__"]) + run[cut:]
        if rng.random() < 0.1:
            run = rng.choice(["_", ""]) + run + rng.choice(["_", ""])
        text = rng.choice(["", "", "", "+", "-", "+-", " -", "- "]) + run
        if rng.random() < 0.1:
            text += rng.choice([".", ".0", "e1", "e", "j", "L", "?"])
        out.append(padded(rng, text) if rng.random() < 0.5 else text)
    return out


def event(**fields: Any) -> NotificationEvent:
    base: dict[str, Any] = {
        "id": "e1",
        "title": "t",
        "message": "m",
        "trigger": NotificationTrigger.IMMEDIATE,
        "timestamp": 1700000000.5,
    }
    base.update(fields)
    return NotificationEvent(**base)


def outcome(make: Callable[[], NotificationEvent]) -> dict[str, Any]:
    try:
        evt = make()
    except Exception as exc:
        return {"error": type(exc).__name__}
    return {"retry_count": evt.retry_count, "max_retries": evt.max_retries}


def plain(value: Any) -> Any:
    """An enum member or a list of them as the JSON that the Rust test reads."""
    if isinstance(value, list):
        return [plain(item) for item in value]
    if isinstance(value, Enum):
        return value.value
    return value


rng = random.Random(20260511)
inputs = SCALARS + structured_ints(rng, 2500)

data: dict = {}
data["enums"] = {
    "NotificationType": [[m.name, m.value] for m in NotificationType],
    "NotificationTrigger": [[m.name, m.value] for m in NotificationTrigger],
    "NotificationPriority": [[m.name, m.value] for m in NotificationPriority],
}

constructed = []
for value in inputs:
    constructed.append(
        {
            "in": value,
            "retry_count": outcome(lambda v=value: event(retry_count=v)),
            "max_retries": outcome(lambda v=value: event(max_retries=v)),
        }
    )
data["construct"] = constructed

assigned = []
for value in inputs:
    evt = event(retry_count=7, max_retries=9)
    try:
        evt.retry_count = value
        retry = evt.retry_count
    except Exception as exc:
        retry = {"error": type(exc).__name__}
    try:
        evt.max_retries = value
        limit = evt.max_retries
    except Exception as exc:
        limit = {"error": type(exc).__name__}
    assigned.append({"in": value, "retry_count": retry, "max_retries": limit})
data["assign"] = assigned

full = []
field_sets: list[dict[str, Any]] = [
    {},
    {
        "id": "evt-1",
        "title": "Title",
        "message": "Body",
        "trigger": NotificationTrigger.DELAYED,
        "types": [NotificationType.BARK, NotificationType.WEB],
        "metadata": {"task_id": "7", "nested": {"a": [1, 2.5, None, True]}},
        "timestamp": 1700000000.25,
        "retry_count": 2,
        "max_retries": 5,
        "priority": NotificationPriority.URGENT,
        "source": "mcp",
        "dedupe_key": "k",
    },
    {"metadata": None, "types": []},
    {"title": "", "message": "\u4e2d\u6587 \U0001f600", "timestamp": 0.0},
    {"types": list(NotificationType), "trigger": NotificationTrigger.FEEDBACK_RECEIVED},
    {"trigger": NotificationTrigger.REPEAT, "priority": NotificationPriority.LOW},
    {"trigger": NotificationTrigger.ERROR, "priority": NotificationPriority.HIGH},
    {"retry_count": "9", "max_retries": 1000},
]
for given in field_sets:
    fields = {"timestamp": 1700000000.5, **given}
    full.append(
        {
            "fields": {key: plain(value) for key, value in fields.items()},
            "dump": event(**fields).model_dump(mode="json"),
        }
    )
data["dump"] = full

write_vectors("notify_models", data)
