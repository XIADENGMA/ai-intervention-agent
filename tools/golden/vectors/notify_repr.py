"""Record vectors for the `repr`, `ascii` and `str` forms that the Bark error texts use.

The error detail of a Bark answer is `str(response.json())`, and the last error of a channel is
`str(metadata["bark_error"])`. Both go through CPython's printing of strings, numbers, lists and
dicts. This recorder holds Python's own output for each of those.
"""

from __future__ import annotations

import random
import sys
import unicodedata
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, ranges, tricky_strings, write_vectors

isolate_config()

SURROGATES = range(0xD800, 0xE000)

data: dict[str, Any] = {}
data["unidata_version"] = unicodedata.unidata_version
# Code points that this Python does not know. A newer Rust may know more and is not wrong.
data["unassigned"] = ranges(
    [cp for cp in range(0x110000) if unicodedata.category(chr(cp)) == "Cn"]
)
data["non_printable"] = ranges(
    [cp for cp in range(0x110000) if cp not in SURROGATES and not chr(cp).isprintable()]
)

# One exact `repr` and `ascii` for the first and last code point of each run of non-printable
# characters, so that the escape form (`\x`, `\u`, `\U`) is checked, not only the decision.
edges: list[str] = []
for first, last in data["non_printable"]:
    for cp in {first, last}:
        if unicodedata.category(chr(cp)) != "Cn" and cp >= 0x80:
            edges.append(chr(cp))

strings: list[str] = [
    "",
    "a",
    "it's",
    'say "hi"',
    "both ' and \"",
    "\\",
    "\\'",
    "'",
    '"',
    "''",
    '""',
    "tab\there",
    "\n\r\t",
    "\x00\x1f\x7f\x80\x9f",
    "a\x00b",
    "\xa0",
    "\xad",
    "é",
    "e\u0301",
    "中文",
    "\u200b",
    "\u2028",
    "\ue000",
    "😀",
    "\U0010ffff",
    "\ufffe",
    "\u00e9\u00a0\u00e9",
    "{'a': 1}",
    "True",
    "None",
    *edges,
    *tricky_strings(31, 400),
]
data["strings"] = [{"in": s, "repr": repr(s), "ascii": ascii(s)} for s in strings]

rng = random.Random(41)


def scalar() -> Any:
    return rng.choice(
        [
            None,
            True,
            False,
            0,
            -1,
            7,
            2**40,
            2**63 - 1,
            2**64 - 1,
            1.0,
            0.1,
            -0.0,
            1e-05,
            1e16,
            1e22,
            123456789.5,
            -2.5e-7,
            "",
            "text",
            "it's",
            'a"b',
            "é中\n",
        ]
    )


def nested(depth: int) -> Any:
    kind = rng.randrange(4) if depth < 3 else 0
    if kind == 1:
        return [nested(depth + 1) for _ in range(rng.randint(0, 3))]
    if kind == 2:
        return {
            rng.choice(["a", "b", "msg", "code", "it's", "", "é", "k k"]): nested(
                depth + 1
            )
            for _ in range(rng.randint(0, 3))
        }
    return scalar()


values: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    1.5,
    "text",
    "",
    [],
    {},
    [1, "two", [3.0]],
    {"a": 1},
    {"message": "invalid key", "code": 400, "ok": False, "data": None},
    {"": ""},
    {"k": {"n": [None, True]}},
    {"it's": "it's", 'q"': 'q"'},
    [[], {}, [[]], [{}]],
    {"float": 1.0, "exp": 1e-05, "big": 1e22, "neg": -0.0},
    *[nested(0) for _ in range(300)],
]
data["values"] = [{"in": v, "repr": repr(v), "str": str(v)} for v in values]

write_vectors("notify_repr", data)
