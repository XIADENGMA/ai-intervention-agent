"""Record Python's `repr()`, `str()`, `bool()` and type names for JSON values.

The MCP server prints client-sent values into error texts and into the text it hands back to
the agent. The Rust port prints them the same way, and these vectors prove it. The ranges of
code points that `str.isprintable()` rejects are recorded too. `repr` writes an escape for
each of them, and the Rust table has to agree with the oracle on every code point.
"""

from __future__ import annotations

import random
from typing import Any

from _util import ranges, tricky_strings, write_vectors

FLOATS = [
    0.0,
    -0.0,
    1.0,
    -1.5,
    0.1,
    0.5,
    1e15,
    1e16,
    1.5e16,
    1e22,
    123456789.123456789,
    1e-4,
    1e-5,
    2.5e-7,
    5e-324,
    1.7976931348623157e308,
    100000.0,
    3.14159,
]
INTS = [0, 1, -1, 7, 255, 1024, 2**31, -(2**31), 2**53, 2**62, -(2**62), 10**15]
STRINGS = [
    "",
    " ",
    "plain",
    "it's",
    'say "hi"',
    'it\'s "both"',
    "back\\slash",
    "tab\there",
    "line\nbreak",
    "cr\rreturn",
    "\x00nul",
    "\x07bell",
    "\x1b[0m",
    "\x7fdel",
    "caf\u00e9",
    "\u00a0nbsp",
    "\u200bzero width",
    "\u2028line sep",
    "\u3000ideographic space",
    "\ufeffbom",
    "\u0301combining",
    "中文",
    "😀",
    "\U000e0001tag",
    "\U0010ffff",
    "\ue000private use",
    "\u0378unassigned",
    "\U000e0080unassigned plane 14",
    "\U00050000unassigned plane 5",
]


def scalar(rng: random.Random) -> Any:
    kind = rng.random()
    if kind < 0.1:
        return None
    if kind < 0.2:
        return rng.choice([True, False])
    if kind < 0.4:
        return rng.choice(INTS)
    if kind < 0.55:
        return rng.choice(FLOATS)
    return rng.choice(STRINGS + TRICKY)


def value(rng: random.Random, depth: int = 0) -> Any:
    if depth >= 3 or rng.random() < 0.6:
        return scalar(rng)
    if rng.random() < 0.5:
        return [value(rng, depth + 1) for _ in range(rng.randint(0, 4))]
    return {
        rng.choice(STRINGS + TRICKY + ["a", "b", "label"]): value(rng, depth + 1)
        for _ in range(rng.randint(0, 4))
    }


TRICKY = tricky_strings(9, 40, max_len=10)


def main() -> None:
    rng = random.Random(57)
    values: list[Any] = [*FLOATS, *INTS, *STRINGS, *TRICKY, None, True, False]
    values += [[], {}, [[]], [{}], {"a": []}, [None, True, 1, 1.5, "x"]]
    for _ in range(900):
        values.append(value(rng))
    cases = []
    for item in values:
        cases.append(
            {
                "in": item,
                "repr": repr(item),
                "str": str(item),
                "bool": bool(item),
                "type": type(item).__name__,
            }
        )
    not_printable = ranges(
        [
            code
            for code in range(0x110000)
            if not 0xD800 <= code <= 0xDFFF and not chr(code).isprintable()
        ]
    )
    write_vectors("mcp_pyrepr", {"values": cases, "not_printable": not_printable})


if __name__ == "__main__":
    main()
