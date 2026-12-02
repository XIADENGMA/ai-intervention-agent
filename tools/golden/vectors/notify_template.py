"""Record vectors for the Bark click-URL template: `str.format` syntax with a forgiving dict.

`render_bark_url_template` runs `string.Formatter().vformat` over a template that a user writes
in the settings page. A name that is not in the values stays as `{name}`, and any error gives an
empty string. The cases cover braces, field names, indexes, conversions and format specs, with
hand-written templates and random compositions of the same parts.
"""

from __future__ import annotations

import importlib
import logging
import random
import string
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, padded, write_vectors

isolate_config()

from ai_intervention_agent import notification_providers  # noqa: E402
from ai_intervention_agent.notification_providers import (  # noqa: E402
    _coerce_bark_format_value,
    render_bark_url_template,
)

logging.disable(logging.CRITICAL)

# The private module that `string.Formatter` uses to split a field name. It has no type stub.
_string = importlib.import_module("_string")


class NoAttributeFormatter(string.Formatter):
    """`string.Formatter` that fails on `{name.attr}` where Python would read the attribute.

    The port treats every attribute access as a failure. Python's answer for a name that exists
    on `str` is the text of a method or a type, with a memory address that changes on every run.
    A case where the two formatters disagree is left out of the vectors.
    """

    def get_field(self, field_name: str, args: Any, kwargs: Any) -> Any:
        first, rest = _string.formatter_field_name_split(field_name)
        obj = self.get_value(first, args, kwargs)
        for is_attr, key in rest:
            if is_attr:
                raise AttributeError(key)
            obj = obj[key]
        return obj, first


def render_without_attributes(template: str, params: dict[str, Any]) -> str:
    real = notification_providers._BARK_TEMPLATE_FORMATTER
    notification_providers._BARK_TEMPLATE_FORMATTER = NoAttributeFormatter()
    try:
        return render_bark_url_template(template, params)
    finally:
        notification_providers._BARK_TEMPLATE_FORMATTER = real


data: dict[str, Any] = {}

coerce_inputs: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -7,
    2**53,
    2**63 - 1,
    2**64 - 1,
    3.5,
    -0.0,
    1e-05,
    1e16,
    1e22,
    0.1,
    "",
    "x",
    " pad ",
    "é中",
    [],
    [1],
    {},
    {"a": 1},
]
data["coerce"] = [{"in": v, "out": _coerce_bark_format_value(v)} for v in coerce_inputs]

REAL = {"task_id": "task-1", "event_id": "evt-9", "base_url": "https://host.test:8080"}
EXTRA = {
    **REAL,
    "title": "Hello World",
    "n": 3,
    "pi": 3.14,
    "flag": True,
    "empty": "",
    "none": None,
    "listy": [1, 2],
    "dicty": {"a": 1},
    "uni": "é中😀",
    "quote": "it's",
    "dq": 'a"b',
    "digits": "12345",
    "width": 7,
    "spec": "*>9",
    "one": "1",
    "٣": "arabic key",
    "²": "sup two",
    "": "empty key",
}
ODD = {
    "task_id": "a%20b%23c",
    "event_id": "",
    "base_url": "",
}
PARAM_SETS: list[dict[str, Any]] = [REAL, EXTRA, ODD, {}]

hand_written = [
    "",
    "   ",
    "https://example.com/t/{task_id}",
    "{base_url}/t/{task_id}?e={event_id}",
    "myapp://open?task={task_id}&event={event_id}",
    "https://example.com/{task_id}/{unknown}",
    "{unknown}",
    "{Task_Id}",
    "{{literal}} {task_id}",
    "{{{task_id}}}",
    "}}{{",
    "{",
    "}",
    "{{",
    "}}",
    "{}}",
    "{{}",
    "a{b",
    "a}b",
    "{task_id",
    "{task_id:",
    "{task_id!",
    "{task_id!r",
    "{task_id:}",
    "{task_id!r}",
    "{task_id!s}",
    "{task_id!a}",
    "{uni!a}",
    "{uni!r}",
    "{quote!r}",
    "{dq!r}",
    "{task_id!x}",
    "{task_id!}",
    "{task_id!rs}",
    "{task_id!r:>12}",
    "{task_id!r:}",
    "{task_id!\x00}",
    "{}",
    "{0}",
    "{00}",
    "{1}",
    "{٣}",
    "{²}",
    "{²}{}",
    "{²}{0}",
    "{task_id}{}",
    "{task_id}{0}",
    "{0}{}",
    "{:x}",
    "{!r}",
    "{[0]}",
    "{[x]}",
    "{[}",
    "{[}]}",
    "{a[}]b}",
    "{task_id[0]}",
    "{task_id[1]}",
    "{task_id[99]}",
    "{task_id[abc]}",
    "{task_id[]}",
    "{task_id[0}",
    "{task_id[0]x}",
    "{task_id[0][0]}",
    "{task_id[0][1]}",
    "{task_id[0].x}",
    "{task_id.upper}",
    "{task_id.__class__}",
    "{task_id.__doc__:.3}",
    "{task_id.}",
    "{task_id..}",
    "{task_id.[0]}",
    "{task_id[٣]}",
    "{task_id[ 0]}",
    "{task_id[-1]}",
    "{task_id[00]}",
    "{task_id[0]]}",
    "{uni[0]}",
    "{uni[1]}",
    "{uni[2]}",
    "{uni[3]}",
    "{digits[4]}",
    "{digits[99999999999999999999999]}",
    "{99999999999999999999999}",
    "{task_id:>10}",
    "{task_id:<10}|",
    "{task_id:^10}|",
    "{task_id:*^12}",
    "{task_id:.3}",
    "{task_id:10.3}",
    "{task_id:.0}",
    "{task_id:.}",
    "{task_id:s}",
    "{task_id:d}",
    "{task_id:x}",
    "{task_id:=5}",
    "{task_id:+}",
    "{task_id:-}",
    "{task_id: }",
    "{task_id:#}",
    "{task_id:z}",
    "{task_id:,}",
    "{task_id:_}",
    "{task_id:5,}",
    "{task_id:05}",
    "{task_id:<05}",
    "{task_id:^05}",
    "{task_id:{width}}",
    "{task_id:>{width}}",
    "{task_id:{width}.{width}}",
    "{task_id:{missing}}",
    "{task_id:{}}",
    "{task_id:{0}}",
    "{task_id:{{}}}",
    "{task_id:{{<5}",
    "{task_id:{n}{n}}",
    "{task_id:{width:{width}}}",
    "{task_id:{width:{width:{width}}}}",
    "{task_id:{spec}}",
    "{task_id:{spec:{one}}}",
    "{task_id:{spec:1}}",
    "|{task_id:{spec:{one}}}|",
    "{task_id:{spec:{one:{one}}}}",
    "{a:{b:{c}}}",
    "{task_id:{width!r}}",
    "{task_id:\u0663\u0664}",
    "{task_id:>\u0663}",
    "{task_id:5.3s}",
    "{task_id:5.3s }",
    "{task_id:s5}",
    "{task_id:**}",
    "{task_id:1 0}",
    "{task_id:99999999999999999999999}",
    "{task_id::>5}",
    "{task_id:}}",
    "{n}",
    "{pi}",
    "{flag}",
    "{none}",
    "{listy}",
    "{dicty}",
    "{empty}",
    "{n:d}",
    "{n:>5}",
    "{ task_id }",
    "{task id}",
    "{a-b}",
    "{é}",
    "{task_id }",
    "{quote}",
    "{dq}",
    " https://example.com/{task_id} ",
    "\thttps://example.com/{task_id}\n",
    "https://example.com/{task_id}\n\n",
    "  {empty}  ",
    "{empty}https://x.test",
    "http://{task_id}.test/{event_id}",
    "https://example.com/{task_id:>5}",
    "x{base_url}y",
    "{base_url}",
    "{base_url:.5}",
    "{event_id!r}",
    "line1\nline2 {task_id}",
]

FIELD_NAMES = [
    "task_id",
    "task_id",
    "event_id",
    "base_url",
    "title",
    "unknown",
    "Task_Id",
    "n",
    "flag",
    "none",
    "uni",
    "empty",
    "digits",
    "width",
    "",
    "0",
    "1",
    "00",
    "\u0663",
    "\u00b2",
    "\u2460",
    "a b",
    "a-b",
    "é",
    " task_id",
    "task_id ",
    "[",
    "]",
    "x[",
    "task\x00id",
]
INDEXES = [
    "",
    "",
    "",
    "",
    "[0]",
    "[1]",
    "[2]",
    "[99]",
    "[abc]",
    "[]",
    "[0",
    "[0]x",
    "[0][0]",
    "[0].x",
    ".x",
    ".",
    "..",
    ".[0]",
    "[\u0663]",
    "[ 0]",
    "[-1]",
    "[00]",
    "[0]]",
    ".upper",
    ".__class__",
    ".__len__",
    "[1:2]",
    "[[0]]",
]
CONVERSIONS = [
    "",
    "",
    "",
    "",
    "!r",
    "!s",
    "!a",
    "!x",
    "!",
    "!rs",
    "!r}",
    "!\x00",
    "!é",
]
SPEC_PARTS = [
    "",
    "",
    "",
    "5",
    ">5",
    "<5",
    "^5",
    "=5",
    "*^9",
    "x<3",
    ".2",
    ".",
    ".0",
    "10.3",
    "s",
    "d",
    "x",
    ",",
    "_",
    "5,",
    "+",
    "-",
    " ",
    "#",
    "z",
    "05",
    "0",
    "\u0663",
    "{n}",
    "{width}",
    ">{width}",
    "{width}.{n}",
    "{missing}",
    "{}",
    "{{",
    "}}",
    "{{}}",
    "{task_id}",
    "{n:{n}}",
    "{n:{n:{n}}}",
    "{n!r}",
    "**",
    "5.3s",
    "5.3s ",
    "s5",
    "1 0",
    "{",
    "}",
]
LITERALS = [
    "https://example.com/",
    "app://open?",
    "/p/",
    "?q=",
    "&",
    "#",
    " ",
    "{{",
    "}}",
    "{",
    "}",
    "x",
    "é",
    "\n",
    "\t",
    "%20",
    "://",
    "=",
    ":",
    "!",
    "[",
    "]",
    ".",
    "\x00",
]


def structured_spec(rng: random.Random) -> str:
    """A format spec that is mostly valid for a string: `[[fill]align][0][width][.precision][s]`."""
    fill = rng.choice(
        ["*", "0", " ", "é", "{{", "}}", "\u0663", "-", "<", ">", "=", "z"]
    )
    align = rng.choice(["", "<", ">", "^", "="])
    zero = rng.choice(["", "", "", "0"])
    width = rng.choice(
        ["", "", "1", "3", "5", "12", "\u0663", "\u0661\u0662", "{n}", "{width}"]
    )
    precision = rng.choice(["", "", ".1", ".3", ".0", ".12", ".", ".{n}", ".\u0662"])
    kind = rng.choice(["", "", "", "s", "d", "r"])
    lead = fill + align if align and rng.random() < 0.6 else align
    return lead + zero + width + precision + kind


def random_field(rng: random.Random) -> str:
    name = rng.choice(FIELD_NAMES) + rng.choice(INDEXES)
    conversion = rng.choice(CONVERSIONS)
    spec = ""
    roll = rng.random()
    if roll < 0.3:
        spec = ":" + "".join(rng.choice(SPEC_PARTS) for _ in range(rng.randint(1, 2)))
    elif roll < 0.6:
        spec = ":" + structured_spec(rng)
    return "{" + name + conversion + spec + "}"


def random_template(rng: random.Random) -> str:
    pieces = []
    for _ in range(rng.randint(1, 4)):
        if rng.random() < 0.55:
            pieces.append(random_field(rng))
        else:
            pieces.append(rng.choice(LITERALS))
    text = "".join(pieces)
    if rng.random() < 0.3:
        text = padded(rng, text)
    if rng.random() < 0.15:
        # An unfinished field: cut the text at a random place.
        text = text[: rng.randint(0, len(text))]
    return text


cases: list[dict[str, Any]] = []


skipped_attribute_cases = 0


def record(template: str, params: dict[str, Any]) -> None:
    global skipped_attribute_cases
    out = render_bark_url_template(template, params)
    if out != render_without_attributes(template, params):
        skipped_attribute_cases += 1
        return
    cases.append({"template": template, "params": params, "out": out})


def spec_template(rng: random.Random) -> str:
    """A field with a mostly valid spec between two bars, so that padding is not stripped."""
    name = rng.choice(
        ["task_id", "title", "uni", "digits", "quote", "dq", "empty", "base_url"]
    )
    conversion = rng.choice(["", "", "", "!r", "!s", "!a"])
    return "|{" + name + conversion + ":" + structured_spec(rng) + "}|"


rng = random.Random(97)
for template in hand_written:
    for params in PARAM_SETS[:3]:
        record(template, params)
for index in range(5000):
    record(random_template(rng), PARAM_SETS[index % len(PARAM_SETS)])
for _ in range(2500):
    record(spec_template(rng), EXTRA)
data["render"] = cases
print(
    f"left out {skipped_attribute_cases} cases that read an attribute", file=sys.stderr
)

write_vectors("notify_template", data)
