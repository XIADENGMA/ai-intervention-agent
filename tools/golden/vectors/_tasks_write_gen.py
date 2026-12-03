"""Random values for the recorders of the write routes.

A `Gen` holds one seeded random source, so the same seed makes the same values on every run. The
values are what a client of the routes might send: words, padded and wide text, texts at the
limits of the routes, numbers under 2**53, and JSON values of any shape. None of them is a number
or an escape that the Rust parser refuses (decision D1).
"""

from __future__ import annotations

import base64
import json
import random
import re
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _uploads_images as pics
from _tasks_write_steps import FORM_TYPE, JSON_TYPE, j

GOOD_IMAGES = [data for _, data, _ in pics.small_images()]
EDIT_CHARS = list('{}[]",:\\ \t\n0123456789.-+eEtrufalsn')
RISKY = re.compile(r"\d{19,}|[eE][+-]?\d{3,}|\\u[dD][89a-fA-F][0-9a-fA-F]{2}")

WORDS = [
    "alpha",
    "beta",
    "gamma",
    "delta",
    "task",
    "prompt",
    "ok",
    "yes",
    "no",
    "x",
    "Zed",
    "review",
    "done",
]
SPACES = [
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\u00a0",
    "\u2003",
    "\u3000",
    "\x1c",
    "\x1f",
    "\x85",
    "\u200b",
    "\ufeff",
]
SYMBOLS = [
    '"',
    "'",
    "\\",
    "/",
    "<",
    ">",
    "&",
    "%",
    "+",
    "=",
    "{",
    "}",
    "[",
    "]",
    ":",
    ",",
    "#",
    "?",
    "*",
    ".",
    "..",
    "-",
    "_",
]
WIDE = [
    "\u4e2d",
    "\u6587",
    "\U0001f600",
    "\u00e9",
    "e\u0301",
    "\u03a9",
    "\u00df",
    "\u0130",
    "\ufb03",
    "\u202e",
    "\u0663",
    "\uff13",
]
LIMITS = [
    15,
    16,
    17,
    31,
    32,
    33,
    63,
    64,
    65,
    199,
    200,
    201,
    499,
    500,
    501,
    511,
    512,
    513,
]
NUMBERS = [
    "0",
    "-1",
    "5",
    "10",
    "30",
    " 30 ",
    "1e3",
    "3.5",
    "+7",
    "1_0",
    "\u0663\u0660",
    "0x10",
]
BOOLS = [
    "true",
    "false",
    "yes",
    "no",
    "on",
    "off",
    "1",
    "0",
    "y",
    "n",
    "selected",
    "checked",
    "",
]
INTS = [
    -1,
    0,
    1,
    2,
    9,
    10,
    11,
    29,
    30,
    31,
    59,
    60,
    61,
    239,
    240,
    241,
    299,
    300,
    301,
    3599,
    3600,
    3601,
    2**31,
    2**32,
    2**53,
]
FLOATS = [0.0, -0.0, 0.5, 1.5, 10.0, 60.0, 240.0, 300.0, 3600.0, 0.001, 123456.789]
LANGUAGES = [
    "en",
    "zh-CN",
    "zh",
    "zh-TW",
    "zh-Hant",
    "en-US,en;q=0.9,zh;q=0.8",
    "fr-FR,fr;q=0.9",
    "*",
    "",
    ";q=0",
    "zh;q=0",
    "EN",
    "zh_CN",
    "de;q=0.5, zh-cn;q=0.9",
    "x" * 200,
]


class Gen:
    """Random values from one seed."""

    def __init__(self, seed: int) -> None:
        self.rng = random.Random(seed)
        self.images_rng = random.Random(seed + 1000)

    def chance(self, probability: float) -> bool:
        return self.rng.random() < probability

    def between(self, low: int, high: int) -> int:
        return self.rng.randint(low, high)

    def pick(self, items: list[Any]) -> Any:
        return items[self.rng.randrange(len(items))]

    def word(self) -> str:
        return str(self.pick(WORDS))

    def pad(self, text: str) -> str:
        return (
            self.pick(SPACES) * self.between(0, 2)
            + text
            + self.pick(SPACES) * self.between(0, 2)
        )

    def sized(self) -> str:
        text = str(self.pick(["x", "\u4e2d", "\U0001f600", "\u00e9"])) * self.pick(
            LIMITS
        )
        return self.pad(text) if self.chance(0.3) else text

    def text(self) -> str:
        kind = self.between(0, 11)
        if kind == 0:
            return ""
        if kind == 1:
            return str(self.pick(SPACES)) * self.between(1, 4)
        if kind in (2, 3):
            return self.word()
        if kind == 4:
            return self.pad(self.word())
        if kind == 5:
            return "".join(self.pick(SYMBOLS) for _ in range(self.between(1, 6)))
        if kind == 6:
            return "".join(self.pick(WIDE) for _ in range(self.between(1, 8)))
        if kind == 7:
            pool = WIDE + SYMBOLS + WORDS
            return self.pad(
                "".join(self.pick(pool) for _ in range(self.between(1, 10)))
            )
        if kind == 8:
            return self.sized()
        if kind == 9:
            return str(self.pick(NUMBERS))
        if kind == 10:
            return str(self.pick(BOOLS))
        return " ".join(self.word() for _ in range(self.between(1, 12)))

    def number(self) -> int | float:
        kind = self.between(0, 5)
        if kind == 0:
            return int(self.pick(INTS))
        if kind == 1:
            return self.between(-1000, 5000)
        if kind == 2:
            return self.between(-(2**53), 2**53)
        if kind == 3:
            return float(self.pick(FLOATS))
        return round(self.rng.uniform(-1000, 5000), self.between(0, 3))

    def scalar(self) -> Any:
        kind = self.between(0, 9)
        if kind == 0:
            return None
        if kind == 1:
            return self.pick([True, False])
        if kind in (2, 3):
            return self.number()
        return self.text()

    def value(self, depth: int = 0) -> Any:
        if depth < 3 and self.chance(0.2):
            if self.chance(0.5):
                return [self.value(depth + 1) for _ in range(self.between(0, 4))]
            return {
                (self.text() if self.chance(0.1) else self.word()): self.value(
                    depth + 1
                )
                for _ in range(self.between(0, 3))
            }
        return self.scalar()

    def field(self, good: Any, odds: float = 0.2) -> Any:
        return self.value() if self.chance(odds) else good()

    def identifier(self) -> Any:
        if self.chance(0.7):
            return f"{self.word()}{self.between(0, 40)}"
        return self.text()

    def words(self) -> str:
        return (
            self.text()
            if self.chance(0.8)
            else " ".join(self.word() for _ in range(self.between(50, 400)))
        )

    def strings(self) -> list[str]:
        return [self.text() for _ in range(self.between(0, 8))]

    def options(self) -> list[Any]:
        items: list[Any] = list(self.strings())
        if items and self.chance(0.15):
            items[self.between(0, len(items) - 1)] = self.scalar()
        return items

    def defaults(self) -> list[Any]:
        out: list[Any] = []
        for _ in range(self.between(0, 8)):
            kind = self.between(0, 9)
            out.append(
                self.pick([True, False])
                if kind < 5
                else self.pick(BOOLS)
                if kind < 8
                else self.number()
            )
        return out

    def timeout(self) -> Any:
        return self.pick(INTS) if self.chance(0.6) else self.between(-5, 4000)

    def language(self) -> dict[str, str]:
        return (
            {"Accept-Language": str(self.pick(LANGUAGES))} if self.chance(0.25) else {}
        )

    def media_type(self) -> str | None:
        if self.chance(0.9):
            return JSON_TYPE
        return self.pick(
            [
                None,
                "text/plain",
                FORM_TYPE,
                "application/json; charset=utf-8",
                "application/vnd.x+json",
                "Application/JSON",
                "application/jsonx",
            ]
        )

    def prompt_images(self) -> list[Any]:
        out: list[Any] = []
        for _ in range(self.between(0, 3)):
            if self.chance(0.7):
                data = self.pick(GOOD_IMAGES)
                if self.chance(0.2):
                    data = self.pick(pics.corruptions(self.images_rng, data))[1]
                out.append({"data": base64.b64encode(data).decode("ascii")})
            else:
                out.append(self.value())
        return out


def document(gen: Gen, value: Any) -> str:
    """The JSON text of a body. One in five has one or two characters changed."""
    if gen.chance(0.8):
        return j(value)
    base = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    text = base
    for _ in range(gen.between(1, 2)):
        if not text:
            break
        at = gen.between(0, len(text) - 1)
        kind = gen.between(0, 3)
        if kind == 0:
            text = text[:at] + text[at + 1 :]
        elif kind == 1:
            text = text[:at] + str(gen.pick(EDIT_CHARS)) + text[at:]
        elif kind == 2:
            text = text[:at] + str(gen.pick(EDIT_CHARS)) + text[at + 1 :]
        else:
            text = text[:at] + text[at] + text[at:]
    return j(value) if RISKY.search(text) else text
