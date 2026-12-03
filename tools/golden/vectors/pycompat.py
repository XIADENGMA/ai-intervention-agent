"""Record vectors for `crate::pycompat`: Python's own answers for text and number rules."""

from __future__ import annotations

import random
import struct
import sys
import unicodedata
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

from _util import (
    isolate_config,
    numeric_strings,
    padded,
    ranges,
    tricky_strings,
    write_vectors,
)

isolate_config()

ALL = range(0x110000)

data: dict = {}
data["unidata_version"] = unicodedata.unidata_version
data["spaces"] = ranges([cp for cp in ALL if chr(cp).isspace()])
data["decimal_digits"] = {
    str(cp): unicodedata.decimal(chr(cp))
    for cp in ALL
    if unicodedata.decimal(chr(cp), None) is not None
}
# Code points that this Python does not know. A newer Rust may know more and is not wrong.
data["unassigned"] = ranges([cp for cp in ALL if unicodedata.category(chr(cp)) == "Cn"])

rng = random.Random(23)
strings = [
    *tricky_strings(5, 500),
    *numeric_strings(rng, 1500),
    "",
    " ",
    "1",
    "1.5",
    "-0",
    "+0.0",
    "1e5",
    "1E+5",
    "1e-5",
    ".5",
    "5.",
    ".",
    "e5",
    "1e",
    "0x1p3",
    "1_000",
    "1__0",
    "_1",
    "1_",
    "1_e5",
    "1e1_0",
    "1._5",
    "1_.5",
    "inf",
    "Inf",
    "-INF",
    "infinity",
    "-Infinity",
    "nan",
    "NaN",
    "+nan",
    "-nan",
    "infinit",
    "1e999",
    "-1e999",
    "1e-999",
    "00012",
    "0.1",
    "9" * 400,
    "\u0663\u0664",
    "\uff11\uff12.\uff15",
    "1\x00",
    "\x001",
    "1 2",
    "1,5",
    "١٢٣",
    "٣.١٤",
]
data["float_from_str"] = []
for text in strings:
    try:
        out = repr(float(text))
    except ValueError:
        out = None
    data["float_from_str"].append({"in": text, "out": out})


def random_float() -> float:
    kind = rng.randrange(4)
    if kind == 0:
        return rng.uniform(-1e6, 1e6)
    if kind == 1:
        return float(rng.randint(-(10**20), 10**20))
    if kind == 2:
        return 10.0 ** rng.randint(-30, 30) * rng.choice([1, 1.5, 9.99, 123456789])
    bits = rng.getrandbits(64)
    value = struct.unpack("<d", struct.pack("<Q", bits))[0]
    return value if value == value and abs(value) != float("inf") else 1.0


floats = [random_float() for _ in range(1500)]
floats += [
    0.0,
    -0.0,
    1.0,
    0.1,
    0.5,
    1e15,
    1e16,
    1e17,
    1e-4,
    1e-5,
    5e-324,
    2.2250738585072014e-308,
    1.7976931348623157e308,
    123456789012345680.0,
    0.30000000000000004,
    100.0,
    1e22,
    1e23,
    # Two shortest candidates of the same length lie equally far from the double: Python
    # takes the even digit, the shortest-digits routine of Rust takes the higher one.
    1119282487916495.25,
    1119282487916495.75,
    -1119282487916495.25,
    4503599627370497.5,
    9007199254740991.5,
]
# Doubles from 2^49 to 2^53 with a fraction, where such ties can occur. A generator of its own
# keeps the draws of `rng` above, and so every other vector, as they were.
tie_rng = random.Random(20261203)
for _ in range(1200):
    whole = tie_rng.randint(2**49, 2**53 - 1)
    fraction = tie_rng.choice(
        [0.0625, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 0.9375]
    )
    floats.append(float(whole) + fraction)
data["float_repr"] = [{"in": f, "out": repr(f)} for f in floats]

split = [padded(rng, t) for t in tricky_strings(9, 400)] + tricky_strings(10, 400)
data["strip_and_split"] = [
    {
        "in": t,
        "strip": t.strip(),
        "rstrip": t.rstrip(),
        "split": t.split(),
        "capitalize": t.capitalize(),
    }
    for t in split
]

write_vectors("pycompat", data)
