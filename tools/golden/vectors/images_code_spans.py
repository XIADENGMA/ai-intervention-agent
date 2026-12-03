"""Record `_inline_code_spans` on the texts of `test_local_image_code_spans_stay_linear_r1122.py`.

The test file pins two things. The spans are the ones that the simple scan finds, and the cost
stays small on a paragraph of runs of every length. This recorder keeps what the first part needs
from Python, so that the Rust replay compares the answer of Python and not only a second scan of
its own:

- `known`: the texts of the file with the spans that Python finds, and the offsets that move them.
- `exhaustive`: every text of up to fourteen characters over a backtick and a letter. The
  answers are too many to keep, so the set holds their SHA-256. The line of a text is the text, a
  tab, its spans as JSON without blanks, and a new line. The texts come in the order of
  `itertools.product`, from the shortest.
- `random`: the 3000 texts that `random.Random(1122)` makes, with the spans at offset 0 and 13.
- `long`: the long texts of the cost tests at the size that the Python file uses, with a summary
  of the answer: the number of spans and the SHA-256 of the spans as JSON.

The reference scan is copied from the test file. The recorder checks that Python agrees with it on
every text before it writes anything, except on the long texts, where the reference would take
minutes.
"""

from __future__ import annotations

import hashlib
import json
import random
import sys
from itertools import product
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import write_vectors

from ai_intervention_agent import local_images as li

# The names are the ones of the test file, so that a reader can look a text up.
KNOWN = [
    "",
    "no code at all",
    "`",
    "``",
    "`a`",
    "``a`` and `b`",
    "`a``",
    "``a`",
    "`a``b`",
    "``a`b`",
    "`a` `b` `c`",
    "` `` ` ``",
    "```a``` `b`",
    "`a` b `c`",
    "`a`b`c`",
    "a `b` c ``d`` e",
]
OFFSETS = (0, 7, 1_000_000)


def simple_scan(paragraph: str, offset: int) -> list[tuple[int, int]]:
    """Reference: for every opener, look at every later run until one has the same length."""
    spans: list[tuple[int, int]] = []
    length = len(paragraph)
    index = 0
    while True:
        opener = paragraph.find("`", index)
        if opener < 0:
            break
        run_end = opener
        while run_end < length and paragraph[run_end] == "`":
            run_end += 1
        run = run_end - opener
        scan = run_end
        close = -1
        while True:
            candidate = paragraph.find("`", scan)
            if candidate < 0:
                break
            candidate_end = candidate
            while candidate_end < length and paragraph[candidate_end] == "`":
                candidate_end += 1
            if candidate_end - candidate == run:
                close = candidate_end
                break
            scan = candidate_end
        if close < 0:
            index = run_end
        else:
            spans.append((offset + opener, offset + close))
            index = close
    return spans


def growing_runs(size: int) -> str:
    """Runs of 1, 2, 3 ... backticks, each followed by a space. No run has a partner."""
    parts: list[str] = []
    total = 0
    length = 1
    while total < size:
        parts.append("`" * length + " ")
        total += length + 1
        length += 1
    return "".join(parts)


def spans_of(text: str, offset: int = 0, *, check: bool = True) -> list[list[int]]:
    """The spans that Python finds. The simple scan is quadratic, so a long text skips it."""
    spans = li._inline_code_spans(text, offset)
    if check and spans != simple_scan(text, offset):
        raise SystemExit(f"Python differs from its own simple scan on {text!r}")
    return [list(span) for span in spans]


def compact(spans: list[list[int]]) -> str:
    return json.dumps(spans, separators=(",", ":"))


def sha(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def known() -> list[dict[str, Any]]:
    return [
        {"text": text, "offset": offset, "spans": spans_of(text, offset)}
        for text in KNOWN
        for offset in OFFSETS
    ]


def exhaustive() -> dict[str, Any]:
    digest = hashlib.sha256()
    count = 0
    for size in range(15):
        for letters in product("`x", repeat=size):
            text = "".join(letters)
            digest.update(f"{text}\t{compact(spans_of(text))}\n".encode())
            count += 1
    return {
        "alphabet": "`x",
        "longest": 14,
        "count": count,
        "sha256": digest.hexdigest(),
    }


def random_texts() -> list[dict[str, Any]]:
    rng = random.Random(1122)
    out = []
    for _ in range(3000):
        pieces = [
            "`" * rng.randint(1, 6) if rng.random() < 0.55 else rng.choice("x ab\n")
            for _ in range(rng.randint(0, 60))
        ]
        text = "".join(pieces)
        out.append(
            {"text": text, "at_0": spans_of(text, 0), "at_13": spans_of(text, 13)}
        )
    return out


def summary(text: str) -> dict[str, Any]:
    spans = spans_of(text, 0, check=False)
    return {"spans": len(spans), "sha256": sha(compact(spans)), "chars": len(text)}


def long_texts() -> dict[str, dict[str, Any]]:
    half = growing_runs(300_000)
    head = "".join("`" * length + " " for length in range(2, 402))
    return {
        "runs_of_every_length": summary(growing_runs(600_000)),
        "partner_comes_late": summary(half + half),
        "openers_before_a_long_tail": summary(head + "` " * 100_000),
    }


def main() -> None:
    data = {
        "recorded_by": "tools/golden/vectors/images_code_spans.py",
        "known": known(),
        "exhaustive": exhaustive(),
        "random": random_texts(),
        "long": long_texts(),
    }
    path = write_vectors("images_code_spans", data)
    print(f"wrote {path}", file=sys.stderr)


if __name__ == "__main__":
    main()
