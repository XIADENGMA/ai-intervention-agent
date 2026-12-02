"""Record vectors for `logging::event`: how `EnhancedLogger.event` prints values and lines.

Three sets. `values` is `_format_event_value` for strings, numbers, booleans and `None`.
`lines` is the text that `event(name, **ctx)` hands to `info`. `code_points` is the verdict on
every single code point as a one-character string: printed bare, quoted, or escaped as `\\xNN`,
`\\uNNNN` or `\\UNNNNNNNN`, which is what `repr` and `str.isprintable` decide. Python 3.13 knows
Unicode 15.1, so the recorder also lists the code points that it has no category for. The Rust
test skips them.

A value in a vector is a tagged JSON object, because JSON has no `None`, `inf` or big integers
that stay apart from floats: `{"s": text}`, `{"b": true}`, `{"i": "123"}`, `{"f": "1.5"}` or
`{"n": null}`.
"""

from __future__ import annotations

import random
import sys
import unicodedata
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, ranges, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import enhanced_logging as el  # noqa: E402

format_value = el.EnhancedLogger._format_event_value


def untag(tagged: dict[str, Any]) -> Any:
    """The Python value that a tagged JSON object stands for."""
    ((tag, payload),) = tagged.items()
    if tag == "s":
        return payload
    if tag == "b":
        return payload
    if tag == "i":
        return int(payload)
    if tag == "f":
        return float(payload)
    assert tag == "n", tag
    return None


def s(text: str) -> dict[str, Any]:
    return {"s": text}


STRINGS = [
    "",
    " ",
    "plain",
    "task-123",
    "a b",
    "a\tb",
    "a\nb",
    "a=b",
    "=",
    'a"b',
    "a'b",
    "it's",
    'say "hi"',
    "both ' and \"",
    "a\\b",
    "\\",
    "\\'",
    "'",
    '"',
    "\x00",
    "\x07",
    "\x1b[0m",
    "\x7f",
    "\x85",
    "\xa0",
    "\xad",
    "é",
    "e\u0301",
    "中文",
    "日本語のテキスト",
    "😀",
    "👨\u200d👩\u200d👧",
    "\u200b",
    "\u2028",
    "\u2029",
    "\u3000",
    "\ufeff",
    "\ue000",
    "\uffff",
    "\ufffe",
    "\U0010ffff",
    "\U000f0000",
    "http://host:8080/path?q=1",
    "a" * 100,
    "x" * 100 + " " + "y" * 100,
    "tab\there and 'quote' and \"double\" and \\ and \x00",
]
NUMBERS: list[dict[str, Any]] = [
    {"n": None},
    {"b": True},
    {"b": False},
    *[
        {"i": str(n)}
        for n in (0, 1, -1, 42, 65535, 2**31, -(2**31), 2**63 - 1, -(2**63))
    ],
    *[{"i": str(n)} for n in (2**64, 2**100, -(2**100), 10**30)],
    *[
        {"f": text}
        for text in (
            "0.0",
            "-0.0",
            "1.0",
            "-1.5",
            "0.1",
            "0.30000000000000004",
            "1e16",
            "1e15",
            "123456789012345.6",
            "1e-4",
            "1e-5",
            "0.0001",
            "1.5e300",
            "5e-324",
            "1.7976931348623157e308",
            "2.5e-8",
            "100.0",
            "3.14159",
            "inf",
            "-inf",
            "nan",
        )
    ],
]

rng = random.Random(1109)
values: list[dict[str, Any]] = [
    *[s(text) for text in STRINGS],
    *[s(text) for text in tricky_strings(1109, 300, 12)],
    *NUMBERS,
]
data: dict[str, Any] = {
    "values": [{"in": value, "out": format_value(untag(value))} for value in values]
}

KEYS = [
    "task_id",
    "stage",
    "reason",
    "n",
    "host",
    "port",
    "duration_ms",
    "a b",
    "é",
    "中文",
    "",
]
NAMES = [
    "task.created",
    "task.failed",
    "",
    "a b",
    "x=y",
    "中文",
    *tricky_strings(1110, 15, 10),
]
lines = []
for _ in range(400):
    context: list[tuple[str, dict[str, Any]]] = [
        (rng.choice(KEYS), rng.choice(values))
        for _ in range(rng.choice([0, 0, 1, 1, 2, 3, 4]))
    ]
    name = rng.choice(NAMES)
    kwargs = {key: untag(value) for key, value in context}
    # Python keeps one value for a repeated key, and Rust prints every pair, so a repeated key
    # would not be a fair case.
    if len(kwargs) != len(context):
        continue
    captured: list[str] = []
    logger = el.EnhancedLogger("vectors.event")
    with mock.patch.object(
        logger, "info", lambda text, sink=captured: sink.append(text)
    ):
        logger.event(name, **kwargs)
    lines.append({"name": name, "context": context, "out": captured[0]})
data["lines"] = lines

# One verdict per code point. A string of one character is only quoted when the character is
# white space or one of `=`, `"`, `'` and the backslash, so the second probe puts a space in
# front, which makes `repr` decide whether the character is printable.


def verdict(text: str, ch: str, cp: int) -> str:
    out = format_value(text)
    if out == text:
        return "bare"
    if out == f"'{text}'":
        return "quoted"
    for kind, escaped in (
        ("x", f"\\x{cp:02x}"),
        ("u", f"\\u{cp:04x}"),
        ("U", f"\\U{cp:08x}"),
    ):
        if out == "'" + text.replace(ch, escaped) + "'":
            return kind
    return "other"


probes: dict[str, dict[str, Any]] = {}
unassigned: list[int] = []
for probe, prefix in (("alone", ""), ("after_space", " ")):
    kinds: dict[int, str] = {}
    special: dict[int, str] = {}
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        ch = chr(cp)
        if probe == "alone" and unicodedata.category(ch) == "Cn":
            unassigned.append(cp)
        kind = verdict(prefix + ch, ch, cp)
        if kind == "other":
            special[cp] = format_value(prefix + ch)
        kinds[cp] = kind
    classes: list[list[Any]] = []
    for cp in sorted(kinds):
        if classes and classes[-1][1] == cp - 1 and classes[-1][2] == kinds[cp]:
            classes[-1][1] = cp
        else:
            classes.append([cp, cp, kinds[cp]])
    probes[probe] = {
        "prefix": prefix,
        "classes": classes,
        "special": [[cp, out] for cp, out in special.items()],
    }
data["code_points"] = {
    "probes": probes,
    "unassigned": ranges(unassigned),
    "unicode_version": unicodedata.unidata_version,
}

write_vectors("logging_event", data)
