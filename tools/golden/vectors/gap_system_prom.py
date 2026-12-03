"""Record the literal values of the Prometheus tests r186 and r202.

The recorder `system_obs_prom` draws its strings and numbers at random. The tests of r186 use fixed
ones: a path with back slashes, a quoted word, a counter of 42, a gauge of 3.14 with one label,
and the three special floats. This recorder runs the real helpers with those values.

- `escape`: `_escape_prom_label_value` (the five tests of `TestEscapePromLabelValue`).
- `labels`: `_format_prom_labels` (the five tests of `TestFormatPromLabels`).
- `metric`: `_format_prom_metric` (the six tests of `TestFormatPromMetric`).
- `event_types`: the keys of `EVENT_SCHEMAS`, which r202 emits one by one, and
  `known_event_types`: what `get_known_event_types()` returns, the same names in alphabetical order.

A number is `["int", "<digits>"]` or `["float", "<text>"]`, as in `system_obs_prom`. A list of
labels is a list of `[key, value]` pairs, so that the order is part of the input.
"""

from __future__ import annotations

import math
from typing import Any

from _util import isolate_config, write_vectors

isolate_config()

from system_obs_prom import enc_number  # noqa: E402

from ai_intervention_agent.sse_event_schemas import (  # noqa: E402
    EVENT_SCHEMAS,
    get_known_event_types,
)
from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402

ESCAPES = [
    r"path\to\file",
    'say "hi"',
    "line1\nline2",
    'path\\with"quote\nand newline',
    "",
]

LABELS: list[dict[str, str] | None] = [
    {},
    None,
    {"version": "1.7.0"},
    {"version": "1.7.0", "git_commit": "abc123"},
    {"path": 'C:\\foo "bar"'},
]

# name, value, help, type, labels
METRICS: list[tuple[str, int | float, str, str, dict[str, str] | None]] = [
    ("aiia_test_total", 42, "A test counter.", "counter", None),
    ("aiia_test_gauge", 3.14, "A test gauge.", "gauge", {"env": "prod"}),
    ("aiia_x", 100, "x", "counter", None),
    ("aiia_x", math.inf, "x", "gauge", None),
    ("aiia_x", -math.inf, "x", "gauge", None),
    ("aiia_x", math.nan, "x", "gauge", None),
]


def pairs(labels: dict[str, str] | None) -> list[list[str]]:
    return [[key, value] for key, value in (labels or {}).items()]


def main() -> None:
    escape = [{"in": text, "out": S._escape_prom_label_value(text)} for text in ESCAPES]
    labels = [
        {"in": pairs(given), "out": S._format_prom_labels(given)} for given in LABELS
    ]
    metric: list[dict[str, Any]] = []
    for name, value, help_text, metric_type, given in METRICS:
        out = S._format_prom_metric(
            name,
            value,
            help_text=help_text,
            metric_type=metric_type,
            labels=given,
        )
        metric.append(
            {
                "name": name,
                "value": enc_number(value),
                "help": help_text,
                "type": metric_type,
                "labels": pairs(given),
                "out": out,
            }
        )
    write_vectors(
        "gap_system_prom",
        {
            "escape": escape,
            "labels": labels,
            "metric": metric,
            "event_types": list(EVENT_SCHEMAS),
            "known_event_types": list(get_known_event_types()),
        },
    )


if __name__ == "__main__":
    main()
