"""Record vectors for the SSE event schemas: the registry and `validate_payload`.

`validate_payload` lists the missing required fields by walking a `frozenset` of strings, and
that order changes from one Python process to the next. The recorder sorts those lines, which is
the only order that a test can rely on. The lines about unexpected fields keep the order of the
payload.
"""

from __future__ import annotations

import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import sse_event_schemas as schemas  # noqa: E402

LOOKUPS = [
    "task_changed",
    "config_changed",
    "log_level_changed",
    "oversize_drop",
    "",
    "Task_Changed",
    "unknown",
    " task_changed",
    "task_changed ",
]
NAMES = [
    *sorted(schemas.EVENT_SCHEMAS),
    "unknown",
    "",
    "TASK_CHANGED",
    "it's",
    'say "hi"',
    "both ' and \"",
    "\u00e9",
    "line\nbreak",
    "tab\t",
    "nul\x00",
    "back\\slash",
    "emoji \U0001f600",
    "\u2028",
    "\x7f",
    "\x80",
    "\xa0",
    "\u200b",
    "x" * 100,
]
KEYS = [
    "extra",
    "it's",
    'say "hi"',
    "both ' and \"",
    "\u00e9",
    "line\nbreak",
    "",
    " ",
    "\u591a",
    "nul\x00",
    "Task_ID",
    "stats ",
    "back\\slash",
]
NON_DICTS: list[Any] = [None, [], [1], "text", "", 0, 5, -1.5, 2.0, True, False]


def registry() -> list[dict[str, Any]]:
    return [
        {
            "name": schema.name,
            "required": sorted(schema.required_fields),
            "optional": sorted(schema.optional_fields),
            "description": schema.description,
            "emitted_by": list(schema.emitted_by),
        }
        for schema in schemas.EVENT_SCHEMAS.values()
    ]


def validate(event_type: str, payload: Any) -> list[str]:
    lines = schemas.validate_payload(event_type, payload)
    prefix = f"event_type {event_type!r}: missing required field "
    missing = sorted(line for line in lines if line.startswith(prefix))
    return [*missing, *(line for line in lines if not line.startswith(prefix))]


def payload_for(rng: random.Random, event_type: str) -> dict[str, Any]:
    """A payload that has most required fields, some optional ones and maybe strangers."""
    schema = schemas.EVENT_SCHEMAS.get(event_type)
    required = sorted(schema.required_fields) if schema else ["task_id"]
    optional = sorted(schema.optional_fields) if schema else []
    payload: dict[str, Any] = {}
    for key in required:
        if rng.random() < 0.8:
            payload[key] = rng.choice([None, 1, "x", [], {}])
    for key in optional:
        if rng.random() < 0.5:
            payload[key] = {"total": 1}
    for _ in range(rng.choice([0, 0, 1, 2, 3])):
        payload[rng.choice(KEYS)] = rng.choice([None, 1, "x"])
    items = list(payload.items())
    rng.shuffle(items)
    return dict(items)


def validation_cases() -> list[dict[str, Any]]:
    rng = random.Random(7)
    cases: list[tuple[str, Any]] = []
    for name in schemas.EVENT_SCHEMAS:
        schema = schemas.EVENT_SCHEMAS[name]
        full = dict.fromkeys(sorted(schema.required_fields), 1)
        cases.append((name, full))
        cases.append((name, {}))
        cases.append((name, {**full, **{key: {} for key in schema.optional_fields}}))
        for key in sorted(schema.required_fields):
            cases.append((name, {k: v for k, v in full.items() if k != key}))
        cases.append((name, {**full, "extra": 1}))
        cases.append((name, {"zz": 1, **full, "aa": 2}))
        for key in KEYS:
            cases.append((name, {**full, key: None}))
    for name in NAMES:
        cases.append((name, {}))
        cases.append((name, {"task_id": 1}))
    for name in schemas.EVENT_SCHEMAS:
        for payload in NON_DICTS:
            cases.append((name, payload))
    for name in tricky_strings(11, 40, 8):
        cases.append((name, payload_for(rng, name)))
        cases.append((name, None))
    for _ in range(300):
        name = rng.choice(list(schemas.EVENT_SCHEMAS))
        cases.append((name, payload_for(rng, name)))
    return [
        {"event_type": name, "payload": payload, "out": validate(name, payload)}
        for name, payload in cases
    ]


def main() -> None:
    data: dict[str, Any] = {"python": sys.version.split()[0]}
    data["registry"] = registry()
    data["known"] = list(schemas.get_known_event_types())
    data["lookups"] = [
        {"name": name, "found": schemas.get_schema(name) is not None}
        for name in LOOKUPS
    ]
    data["validate"] = validation_cases()
    write_vectors("tasks_schemas", data)


if __name__ == "__main__":
    main()
