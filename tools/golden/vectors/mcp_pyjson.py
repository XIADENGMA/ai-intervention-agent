"""Record `json.dumps` for the text forms that the MCP process prints.

The info resource prints with the default separators and `ensure_ascii=True`. `--print-config`
and the config file print with `indent=2` and `ensure_ascii=False`. The Rust side keeps one
writer (`config/pyjson.rs`) for all of them. This recorder feeds it values of every kind and
records every mix of the two options, so that the replay test can check each form.
"""

from __future__ import annotations

import json
import random
from typing import Any

from _util import tricky_strings, write_vectors

INTS = [
    0,
    1,
    -1,
    7,
    255,
    65536,
    2**31,
    -(2**31),
    2**53,
    2**63 - 1,
    -(2**63),
    2**63,
    2**64 - 1,
]
FLOATS = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    0.1,
    0.2,
    1.5,
    2.5,
    100.0,
    123456789.0,
    1234567890123456.0,
    1e15,
    1e16,
    1.5e16,
    1e17,
    1e21,
    1e22,
    1e100,
    1.7976931348623157e308,
    5e-324,
    2.2250738585072014e-308,
    1e-4,
    1e-5,
    0.0001,
    0.00001234,
    1e-7,
    3.14159,
    2.718281828459045,
    1 / 3,
    0.1 + 0.2,
    9007199254740993.0,
    4.35,
    123456789012345678.0,
]
TEXTS = [
    "",
    "a",
    " ",
    "~",
    "\x00",
    "\x1f",
    "\x7f",
    "\x85",
    "\xa0",
    "é",
    "e\u0301",
    "中",
    "😀",
    "\U0010ffff",
    "\ud7ff",
    "\ue000",
    "\uffff",
    "\u2028",
    "\u2029",
    "\u200b",
    "\ufeff",
    '"',
    "\\",
    '\\"',
    "/",
    "<script>&amp;</script>",
    "line\nbreak",
    "tab\there",
    "cr\rlf\n",
    "\b\f\x0b",
    "a\x00b",
    "名字 with space",
]
KEYS = ["", "a", "b", "key", "a b", "é", "中", "😀", "\n", '"', "\\", "\x7f", "z"]
FORMS = [
    (ensure_ascii, indent)
    for indent in (None, 0, 2, 4)
    for ensure_ascii in (True, False)
]


def random_value(rng: random.Random, texts: list[str], depth: int) -> Any:
    kinds = ["int", "float", "text", "null", "bool"]
    if depth > 0:
        kinds += ["list", "list", "dict", "dict"]
    kind = rng.choice(kinds)
    if kind == "int":
        return rng.choice(INTS)
    if kind == "float":
        return rng.choice(FLOATS)
    if kind == "text":
        return rng.choice(texts)
    if kind == "null":
        return None
    if kind == "bool":
        return rng.choice([True, False])
    if kind == "list":
        return [random_value(rng, texts, depth - 1) for _ in range(rng.randint(0, 4))]
    keys = rng.sample(KEYS, rng.randint(0, 4))
    return {key: random_value(rng, texts, depth - 1) for key in keys}


def main() -> None:
    texts = [*TEXTS, *tricky_strings(51, 80)]
    rng = random.Random(52)
    values: list[Any] = [None, True, False, *INTS, *FLOATS, *texts]
    values += [
        [],
        {},
        [[]],
        [{}],
        {"a": []},
        {"a": {}},
        [1, [2, [3, []]]],
        {"a": {"b": {"c": [1, {"d": None}]}}},
        {"é": "中", "😀": 1, "": 2, "a b": 3, "\n": 4, '"': 5},
        [1, 2.5, "x", None, True, [], {}],
    ]
    values += [random_value(rng, texts, 4) for _ in range(160)]
    cases = []
    for value in values:
        forms = [
            {
                "ensure_ascii": ensure_ascii,
                "indent": indent,
                "out": json.dumps(value, ensure_ascii=ensure_ascii, indent=indent),
            }
            for ensure_ascii, indent in FORMS
        ]
        cases.append({"in": value, "forms": forms})
    write_vectors("mcp_pyjson", {"values": cases})


if __name__ == "__main__":
    main()
