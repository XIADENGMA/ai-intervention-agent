"""Record vectors for `web::sse::format` and `web::sse::mode`: the pure helpers of the SSE bus.

Sets:

- `heartbeat`: `_format_sse_heartbeat_payload(now)` for a wall-clock reading.
- `gap_warning`: `_format_sse_gap_warning_payload(after_id)`.
- `oversize_drop`: `_format_sse_oversize_drop_payload(name, size, limit)`.
- `serialize`: `_serialize_sse_payload(data)`, the text that goes after `data:`.
- `exceeds`: `_sse_serialized_utf8_exceeds_limit(text, limit)`.
- `mode`: `_read_sse_schema_validate_mode()` for a value of `AIIA_SSE_SCHEMA_VALIDATE`, and whether
  the bus warns about the value when it starts.

A number that JSON cannot carry is written as `{"float": "nan"}` (or `inf`, `-inf`). A payload keeps
to what `json.loads` returns for text that fits a 64-bit integer, so that both sides read the same
value.
"""

from __future__ import annotations

import os
import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent.web_ui_routes import task as task_routes  # noqa: E402

LIMITS = [0, 1, 3, 4, 7, 8, 16, 100, 1000, 262144]


def heartbeat_inputs() -> list[Any]:
    floats = [
        0.0,
        -0.0,
        0.4,
        0.5,
        0.999999,
        1.0,
        1.9,
        -0.4,
        -0.5,
        -1.0,
        -1.9,
        -2.5,
        59.999,
        1_700_000_000.0,
        1_700_000_000.4,
        1_700_000_000.999,
        1_700_000_024.9999999,
        4_102_444_800.5,
        9_007_199_254_740_992.0,
        1e15,
        1e17,
        1e22,
        1.5e300,
        -1e22,
        5e-324,
    ]
    ints = [0, 1, -1, 7, 1_700_000_000, 9_007_199_254_740_992, -9_007_199_254_740_992]
    special = [{"float": "nan"}, {"float": "inf"}, {"float": "-inf"}]
    return [*floats, *ints, *special]


def python_value(value: Any) -> Any:
    if isinstance(value, dict) and set(value) == {"float"}:
        return float(value["float"])
    return value


def payload_inputs() -> list[Any]:
    rng = random.Random(41)
    plain: list[Any] = [
        None,
        False,
        True,
        0,
        1,
        -1,
        0.0,
        -0.0,
        1.0,
        0.5,
        -2.5,
        1e-05,
        1e16,
        1.5e300,
        0.1,
        123456789012345678,
        9223372036854775807,
        -9223372036854775808,
        "",
        " ",
        "text",
        [],
        [0],
        [None],
        [[]],
        {},
        {"a": None},
        {"a": 0},
        {"": ""},
        {"task_id": "t1", "old_status": None, "new_status": "active"},
        {
            "task_id": "t1",
            "old_status": None,
            "new_status": "active",
            "stats": {"total": 1, "pending": 0, "active": 1, "completed": 0, "max": 10},
        },
        {"reason": "config_file_modified", "hint": "Reload the page"},
        {"b": 1, "a": 2, "c": [3, {"z": 1, "y": 2}]},
        {"key with space": "v", "quote": 'say "hi"', "slash": "a\\b"},
        {"unicode": "\u00e9\u4e2d\u6587\U0001f600", "accent": "e\u0301"},
        {"control": "\x00\x01\x08\x09\x0a\x0c\x0d\x1f\x7f"},
        {"separators": "\u2028\u2029\x85\xa0\u200b\ufeff"},
        {"nested": {"deep": {"deeper": [1, [2, [3, [4]]]]}}},
        {"floats": [0.1, 1.0, 2.5e-07, 1e22, -0.0, 100.0]},
        {"bools": [True, False, None]},
    ]
    for text in tricky_strings(13, 40, 12):
        plain.append({"s": text})
        plain.append(text)
    for _ in range(40):
        plain.append(
            {
                "".join(
                    rng.choice("abc\u00e9\u4e2d") for _ in range(rng.randint(0, 4))
                ): [
                    rng.choice([None, 1, 2.5, "x", True, "\u00e9"])
                    for _ in range(rng.randint(0, 3))
                ]
                for _ in range(rng.randint(0, 4))
            }
        )
    return plain


def exceeds_inputs() -> list[str]:
    texts = [
        "",
        "a",
        "abc",
        "abcd",
        "abcdefgh",
        "\u00e9",
        "\u00e9\u00e9",
        "\u4e2d",
        "\u4e2d\u6587",
        "\U0001f600",
        "\U0001f600\U0001f600",
        "ab\u00e9",
        "x" * 25,
        "x" * 26,
        "\u4e2d" * 8,
        "\u4e2d" * 9,
        "x" * 255,
        "x" * 256,
        "\U0001f600" * 25,
        "\U0001f600" * 26,
        "\u00e9" * 500,
    ]
    texts.extend(tricky_strings(17, 40, 10))
    return texts


def mode_inputs() -> list[str | None]:
    return [
        None,
        "",
        " ",
        "off",
        "OFF",
        " Off ",
        "warn",
        "WARN",
        "Warn",
        "  warn\n",
        "strict",
        "STRICT",
        "\tStrict\t",
        "\u3000warn\u3000",
        "\xa0strict\xa0",
        "\u2003off\u2003",
        "warn\x1c",
        "warning",
        "warns",
        "w",
        "on",
        "true",
        "1",
        "0",
        "no",
        "loud",
        "strict warn",
        "W\u00e4rn",
        "\u212aeep",
        "STRICT\u0131",
        "\u0130",
        "\u017ftrict",
        "ST\u017fICT",
    ]


def with_env(value: str | None) -> tuple[str, bool]:
    key = task_routes._SSE_SCHEMA_VALIDATE_ENV_VAR
    previous = os.environ.get(key)
    if value is None:
        os.environ.pop(key, None)
    else:
        os.environ[key] = value
    try:
        mode = task_routes._read_sse_schema_validate_mode()
        raw = os.environ.get(key, "").strip().lower()
        warns = bool(raw) and raw not in task_routes._SSE_SCHEMA_VALIDATE_VALID_MODES
    finally:
        if previous is None:
            os.environ.pop(key, None)
        else:
            os.environ[key] = previous
    return mode, warns


def main() -> None:
    data: dict[str, Any] = {"python": sys.version.split()[0]}
    data["heartbeat"] = [
        {
            "now": value,
            "out": task_routes._format_sse_heartbeat_payload(python_value(value)),
        }
        for value in heartbeat_inputs()
    ]
    after_ids = [-(10**15), -100, -2, -1, 0, 1, 2, 9, 10, 127, 128, 10**9, 10**15]
    data["gap_warning"] = [
        {
            "after_id": after_id,
            "out": task_routes._format_sse_gap_warning_payload(after_id),
        }
        for after_id in after_ids
    ]
    names = [
        "task_changed",
        "config_changed",
        "log_level_changed",
        "",
        " ",
        "it's",
        'say "hi"',
        "a\\b",
        "line\nbreak",
        "tab\t",
        "nul\x00",
        "\x7f",
        "\u00e9",
        "\u4e2d\u6587",
        "\U0001f600",
        "\u2028",
        "x" * 50,
        *tricky_strings(19, 30, 10),
    ]
    sizes = [(0, 0), (1, 262144), (262145, 262144), (300_000, 262144), (10**9, 10**6)]
    data["oversize_drop"] = [
        {
            "name": name,
            "size": size,
            "limit": limit,
            "out": task_routes._format_sse_oversize_drop_payload(name, size, limit),
        }
        for name in names
        for size, limit in sizes
    ]
    data["serialize"] = []
    for payload in payload_inputs():
        shown, text = task_routes._serialize_sse_payload(payload)
        data["serialize"].append({"data": payload, "text": text, "falsy": not shown})
    data["exceeds"] = [
        {
            "text": text,
            "limit": limit,
            "out": list(task_routes._sse_serialized_utf8_exceeds_limit(text, limit)),
        }
        for text in exceeds_inputs()
        for limit in LIMITS
    ]
    data["mode"] = []
    for value in mode_inputs():
        mode, warns = with_env(value)
        data["mode"].append({"env": value, "mode": mode, "warns": warns})
    write_vectors("sse_format", data)


if __name__ == "__main__":
    main()
