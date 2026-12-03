"""Record the options of a task as the MCP path cleans them, with the inputs of two Python tests.

`tests/test_predefined_options_dual_path_parity_cr10_f3.py` feeds `validate_input_with_defaults`
the shapes of option that the MCP tool accepts. `tests/test_http_task_options_match_the_mcp_path_r930.py`
creates a task over HTTP from a list of labels and a list of recommendations and compares what
is stored with what the MCP path makes of the same labels. `tasks_gap_routes.py` plays the HTTP
half and checks the equality while it records; this file records the MCP half for the Rust test.

The shape of a case is that of `mcp_options.json`: `out` is `{"ok": [message, labels, defaults]}`
or `{"error": text, "type": name}`.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import server_config as sc  # noqa: E402

LONG = "L" * (sc.MAX_OPTION_LENGTH + 5)
CUT = "L" * sc.MAX_OPTION_LENGTH + sc.OPTION_TRUNCATION_MARK

# (case id, labels, recommendations): `SAME_INPUT_SAME_TASK` of the r930 test.
PARITY: list[tuple[str, list[str], list[Any]]] = [
    ("blank-first-recommended", [" ", "A", "B"], [True, False, False]),
    ("blank-middle", ["A", "", "B"], [False, True, False]),
    ("two-blanks", ["A", "\t", "B", " ", "C"], [False, True, False, True, False]),
    ("padded-label", ["  Yes  ", "No"], [False, True]),
    ("overlong-label", [LONG, "B"], [True, False]),
    ("fewer-defaults", ["A", "B", "C"], [True]),
    ("more-defaults", ["A"], [False, True]),
    ("written-defaults", ["A", "B", "C"], ["yes", 0, "selected"]),
    ("all-blank", ["", " "], [True, True]),
]

# The `mcp_input` of each call of `assertDualPathEquivalent` in the cr10_f3 test.
DUAL: list[list[Any]] = [
    [{"label": "Apply", "default": True}],
    [
        {"label": "Yes", "default": True},
        {"label": "No", "default": False},
        {"label": "Maybe", "default": True},
    ],
    [{"label": "Continue"}],
    [{"text": "Submit", "default": True}],
    [{"value": "Reject", "default": False}],
    [{"label": "Pin", "selected": True}],
    [{"label": "Star", "checked": True}],
    ["A", "B", "C"],
    ["Quick", {"label": "Verbose", "default": True}, "Skip"],
    [{"label": "A", "default": 1}],
    [{"label": "B", "default": 0}],
    *[
        [{"label": "X", "default": truthy}]
        for truthy in ("true", "TRUE", "1", "yes", "y", "on", "selected")
    ],
    [{"label": "Y", "default": "no"}],
]


def through_mcp(labels: list[str], defaults: list[Any]) -> list[Any]:
    """`_through_mcp` of the r930 test: the labels as the MCP tool gets them."""
    items = [
        {"label": label, "default": defaults[i] if i < len(defaults) else False}
        for i, label in enumerate(labels)
    ]
    return list(sc.validate_input_with_defaults("p", items)[1:])


def run(prompt: Any, options: Any) -> dict[str, Any]:
    try:
        cleaned, labels, defaults = sc.validate_input_with_defaults(prompt, options)
    except Exception as error:
        return {"error": str(error), "type": type(error).__name__}
    return {"ok": [cleaned, labels, defaults]}


def cases() -> list[dict[str, Any]]:
    inputs: list[tuple[Any, Any]] = [("Continue?", options) for options in DUAL]
    for _name, labels, defaults in PARITY:
        items = [
            {"label": label, "default": defaults[i] if i < len(defaults) else False}
            for i, label in enumerate(labels)
        ]
        inputs.append(("p", items))
    return [
        {"prompt": prompt, "options": options, "out": run(prompt, options)}
        for prompt, options in inputs
    ]


def main() -> None:
    write_vectors("tasks_gap_options", {"cases": cases()})


if __name__ == "__main__":
    main()
