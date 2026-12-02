"""Shared helpers for vector recorders.

A recorder imports the Python baseline, calls a function on a list of inputs, and writes the
inputs with the outputs to `contract/vectors/<name>.json`. A Rust test replays the inputs and
compares. Inputs must survive JSON, so non-finite floats and huge integers are not used as
numbers: write them as strings, which Python's `float()` and `int()` also accept.

Run a recorder from the repository root:

    PYTHONPATH=src python tools/golden/vectors/<name>.py
"""

from __future__ import annotations

import gzip
import json
import os
import random
import sys
import tempfile
from pathlib import Path
from typing import Any

REPO = Path(__file__).resolve().parents[3]
VECTOR_DIR = REPO / "contract" / "vectors"

# Code points that expose the differences between Python's text rules and a naive port:
# every kind of white space, control characters, combining marks, emoji, CJK, right-to-left,
# characters that Go's JSON encoder escapes, and the ends of the Unicode ranges.
_ASCII = list("abcXYZ019 _-.:/?#&=<>\"'\\")
_CONTROL = [
    "\t",
    "\n",
    "\r",
    "\x0b",
    "\x0c",
    "\x1c",
    "\x1d",
    "\x1e",
    "\x1f",
    "\x7f",
    "\x85",
]
_SPACE = [
    "\xa0",
    "\u1680",
    "\u2000",
    "\u200a",
    "\u2028",
    "\u2029",
    "\u202f",
    "\u205f",
    "\u3000",
]
_MARKS = [
    "\u200b",
    "\u200d",
    "\ufeff",
    "\u0301",
    "\u00e9",
    "e\u0301",
    "\u0130",
    "\u03a3",
    "\u00df",
]
_SCRIPTS = [
    "中",
    "文",
    "日本",
    "한",
    "\u05d0",
    "\u0627",
    "😀",
    "👨\u200d👩\u200d👧",
    "\U0010ffff",
]
_DIGITS_AND_TWINS = [
    "\u0660",
    "\u0661",
    "\u06f1",
    "\uff11",
    "\u017f",
    "\u212a",
    "\u212b",
    "\u0131",
]
TRICKY_CHARS = [*_ASCII, *_CONTROL, *_SPACE, *_MARKS, *_SCRIPTS, *_DIGITS_AND_TWINS]

# Characters that Python's case-insensitive matching treats as equal to an ASCII letter, and
# the white space that `str.split()` knows. A structured generator picks from these.
CASE_VARIANTS = {
    "s": ["s", "S", "\u017f"],
    "k": ["k", "K", "\u212a"],
    "i": ["i", "I", "\u0131", "\u0130"],
}
SPACES = [
    " ",
    "\t",
    "\n",
    "\r",
    "\x0b",
    "\x0c",
    "\x1c",
    "\x1f",
    "\x85",
    "\xa0",
    "\u2003",
    "\u3000",
]


def case_mix(rng: random.Random, word: str) -> str:
    """`word` with every letter in a random case, and the odd Unicode case twins where Python has them."""
    out = []
    for ch in word:
        options = CASE_VARIANTS.get(ch.lower(), [ch.lower(), ch.upper()])
        out.append(rng.choice(options))
    return "".join(out)


def padded(rng: random.Random, text: str) -> str:
    """`text` with random white space on both sides."""
    left = "".join(rng.choice(SPACES) for _ in range(rng.randint(0, 2)))
    right = "".join(rng.choice(SPACES) for _ in range(rng.randint(0, 2)))
    return left + text + right


def _run(rng: random.Random, digits: str, length: int) -> str:
    return "".join(rng.choice(digits) for _ in range(length))


def numeric_strings(rng: random.Random, count: int) -> list[str]:
    """Numbers as text, formatted in the ways that `float()` accepts and rejects."""
    digit_sets = [
        "0123456789",
        "\u0660\u0661\u0662\u0663\u0664\u0665\u0666\u0667\u0668\u0669",
        "\uff10\uff11\uff12\uff13\uff14\uff15\uff16\uff17\uff18\uff19",
    ]
    out = []
    for _ in range(count):
        digits = rng.choice(digit_sets)
        mantissa = _run(rng, digits, rng.randint(0, 4))
        if rng.random() < 0.5:
            mantissa += rng.choice([".", "._", "_."]) + _run(
                rng, digits, rng.randint(0, 3)
            )
        if rng.random() < 0.3 and len(mantissa) > 2:
            cut = rng.randint(1, len(mantissa) - 1)
            mantissa = mantissa[:cut] + "_" + mantissa[cut:]
        text = rng.choice(["", "", "+", "-", "--"]) + mantissa
        if rng.random() < 0.25:
            text += rng.choice(["e", "E", "e+", "e-", "e_"]) + _run(
                rng, digits, rng.randint(0, 3)
            )
        if rng.random() < 0.05:
            text = rng.choice(
                ["inf", "-Inf", "+INFINITY", "nan", "-NaN", "infinit", "nan(1)"]
            )
        out.append(padded(rng, text))
    return out


def ranges(code_points: list[int]) -> list[list[int]]:
    """Sorted code points as inclusive `[first, last]` ranges, which keeps big sets small."""
    out: list[list[int]] = []
    for cp in code_points:
        if out and out[-1][1] == cp - 1:
            out[-1][1] = cp
        else:
            out.append([cp, cp])
    return out


def isolate_config() -> Path:
    """Point the baseline at a temp config file so that a recorder never reads the user's own."""
    tmp = Path(tempfile.mkdtemp(prefix="aiia-vectors-"))
    os.environ["AI_INTERVENTION_AGENT_CONFIG_FILE"] = str(tmp / "config.toml")
    return tmp


def tricky_strings(seed: int, count: int, max_len: int = 24) -> list[str]:
    """`count` strings built from `TRICKY_CHARS`, the same on every run for one seed."""
    rng = random.Random(seed)
    out = []
    for _ in range(count):
        length = rng.randint(0, max_len)
        out.append("".join(rng.choice(TRICKY_CHARS) for _ in range(length)))
    return out


GZIP_ABOVE_BYTES = 256 * 1024
MAX_STORED_BYTES = 400 * 1024


def write_vectors(name: str, data: dict[str, Any]) -> Path:
    """Write `contract/vectors/<name>.json`, or `.json.gz` when the JSON passes 256 KB.

    The gzip header carries no time and no file name, so the same data gives the same bytes.
    The Rust loader reads either form. The file in git stays under 400 KB.
    """
    VECTOR_DIR.mkdir(parents=True, exist_ok=True)
    plain = VECTOR_DIR / f"{name}.json"
    packed = VECTOR_DIR / f"{name}.json.gz"
    raw = (json.dumps(data, ensure_ascii=False, indent=1) + "\n").encode("utf-8")
    if len(raw) > GZIP_ABOVE_BYTES:
        plain.unlink(missing_ok=True)
        with open(packed, "wb") as raw_file:
            with gzip.GzipFile(filename="", mode="wb", fileobj=raw_file, mtime=0) as gz:
                gz.write(raw)
        path = packed
    else:
        packed.unlink(missing_ok=True)
        plain.write_bytes(raw)
        path = plain
    size = path.stat().st_size
    print(
        f"{path.relative_to(REPO)}  {size / 1024:.0f} KB stored, {len(raw) / 1024:.0f} KB of JSON",
        file=sys.stderr,
    )
    if size > MAX_STORED_BYTES:
        raise SystemExit(f"{path} is over 400 KB stored. Record fewer cases.")
    return path
