"""Record the input cleaning of `server_config.py`.

`validate_input_with_defaults` turns the `message` and `predefined_options` of a tool call
into the text and the labelled options of a task. It accepts three shapes of option, reads
alias keys, drops what it cannot use and cuts long labels. The cases cover each shape with
odd values for every field.
"""

from __future__ import annotations

import random
from typing import Any

from _util import isolate_config, padded, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import server_config as sc  # noqa: E402

DEFAULT_VALUES: list[Any] = [
    True,
    False,
    0,
    1,
    -1,
    2,
    0.0,
    -0.0,
    0.5,
    1e-320,
    "true",
    "TRUE",
    " Yes ",
    "y",
    "ON",
    "selected",
    "SELECTED\n",
    "1",
    "0",
    "false",
    "no",
    "",
    "t",
    "\u212a",
    "tru\u0435",
    None,
    [],
    [True],
    {},
    {"a": 1},
]
LABELS: list[Any] = [
    "A",
    " padded ",
    "",
    "   ",
    "\t\n",
    "\u3000",
    "中文",
    "line one\nline two",
    "emoji 😀",
    None,
    7,
    1.5,
    True,
    [],
    ["x"],
    {},
    {"label": "nested"},
]
LONG_LABELS: list[Any] = [
    "a" * 10_000,
    "a" * 10_001,
    "é" * 10_002,
    " " + "b" * 10_000 + " ",
    " " + "b" * 10_001 + " ",
]
PROMPTS: list[Any] = [
    "hello",
    "  padded \n",
    "",
    "   ",
    "\u3000\u00a0",
    "中文\nline",
    "emoji 😀",
    None,
    7,
    1.5,
    True,
    False,
    [],
    ["a"],
    {},
    {"a": 1},
]


def label_keys(rng: random.Random) -> dict[str, Any]:
    keys = rng.sample(["label", "text", "value"], rng.randint(0, 3))
    return {key: rng.choice(LABELS) for key in keys}


def default_keys(rng: random.Random) -> dict[str, Any]:
    keys = rng.sample(["default", "selected", "checked"], rng.randint(0, 3))
    return {key: rng.choice(DEFAULT_VALUES) for key in keys}


def random_option(rng: random.Random) -> Any:
    shape = rng.random()
    if shape < 0.25:
        return rng.choice(LABELS)
    if shape < 0.65:
        item = {**label_keys(rng), **default_keys(rng)}
        if rng.random() < 0.2:
            item["extra"] = rng.choice(DEFAULT_VALUES)
        return item
    if shape < 0.9:
        size = rng.choice([0, 1, 1, 2, 2, 3])
        parts = [
            rng.choice(LABELS) if i == 0 else rng.choice(DEFAULT_VALUES)
            for i in range(size)
        ]
        return parts
    return rng.choice([None, 5, 1.5, True, False])


def run(prompt: Any, options: Any) -> dict[str, Any]:
    try:
        cleaned, labels, defaults = sc.validate_input_with_defaults(prompt, options)
    except Exception as error:
        return {"error": str(error), "type": type(error).__name__}
    return {"ok": [cleaned, labels, defaults]}


def main() -> None:
    rng = random.Random(7)
    cases: list[dict[str, Any]] = []

    def add(prompt: Any, options: Any) -> None:
        cases.append(
            {"prompt": prompt, "options": options, "out": run(prompt, options)}
        )

    for prompt in PROMPTS:
        add(prompt, None)
        add(prompt, [])
        add(prompt, ["a", {"label": "b", "default": True}])
    for text in tricky_strings(11, 60):
        add(text, None)
        add(padded(rng, text), [text])
    for label in [*LABELS, *LONG_LABELS]:
        add("p", [label])
        add("p", [{"label": label}])
        add("p", [{"text": label, "selected": True}])
        add("p", [{"value": label, "checked": 1}])
        add("p", [[label]])
        add("p", [[label, True]])
    for value in DEFAULT_VALUES:
        add("p", [{"label": "x", "default": value}])
        add("p", [{"label": "x", "selected": value}])
        add("p", [{"label": "x", "checked": value}])
        add("p", [["x", value]])
        add("p", [{"label": "x", "default": None, "selected": value, "checked": True}])
    add("p", [{"label": None, "text": "T", "value": "V"}])
    add("p", [{"label": None, "text": None, "value": "V"}])
    add("p", [{"label": "", "text": "T"}])
    add("p", [["a", True, "ignored"], ("b",), [], {}, "", None, 3])
    for _ in range(600):
        count = rng.choice([0, 1, 2, 3, 5, 8])
        add(rng.choice(PROMPTS[:8]), [random_option(rng) for _ in range(count)])

    probes = []
    for count in (999_999, 1_000_000, 1_000_001, 1_000_007):
        text = "é" * count
        cleaned = sc.validate_input_with_defaults(text, None)[0]
        probes.append(
            {
                "unit": "é",
                "count": count,
                "length": len(cleaned),
                "tail": cleaned[-6:],
            }
        )
    for count in (999_998, 1_000_001):
        text = " " + "x" * count + " "
        cleaned = sc.validate_input_with_defaults(text, None)[0]
        probes.append(
            {
                "unit": "x",
                "count": count,
                "pad": True,
                "length": len(cleaned),
                "tail": cleaned[-6:],
            }
        )
    write_vectors("mcp_options", {"cases": cases, "message_limit": probes})


if __name__ == "__main__":
    main()
