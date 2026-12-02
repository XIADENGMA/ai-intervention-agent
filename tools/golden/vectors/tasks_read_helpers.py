"""Record vectors for the helpers that the task read routes share.

`web_ui_routes/task.py` decides what a task id may hold, how an export writes a prompt, an
option or an id into Markdown, how a query string becomes a flag or a point in time, how an
answer loses its image bytes, and how the JSON export is written. The replay in
`crates/ai-intervention-agent/tests/vectors_tasks_read_helpers.rs` calls the Rust copies on the
same inputs.

Nine sets:

- `task_ids`: `_task_id_unusable_reason`, the reason text or null.
- `fences`: `_longest_backtick_run`, `_markdown_fence` and `_markdown_code_span` for one text.
- `list_items`: `_markdown_list_item`.
- `bools`: `_parse_bool_query`.
- `since`: `_parse_since_iso`, as the ISO text of the answer and the error text.
- `modified`: `_task_modified_since` for a task with a creation and a completion moment.
- `strip`: `_strip_images_from_result`, the answer and whether it is the object that went in.
- `dumps`: `json.dumps(value, ensure_ascii=False, indent=2)`, the writer of the JSON export.
- `cuts`: `task.prompt[:100]`, the list route's cut, on strings with astral characters.

Numbers beyond 64 bits and non-finite floats are left out: decision D1 refuses them in Rust.
"""

from __future__ import annotations

import json
import random
import sys
from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import SPACES, TRICKY_CHARS, case_mix, isolate_config, padded, write_vectors

isolate_config()

from ai_intervention_agent.web_ui_routes import task as routes  # noqa: E402

rng = random.Random(1204)

# The pieces that a Markdown text is built from: runs of backticks of every length, the three
# line breaks CommonMark knows and the separators that it does not, spaces and plain text.
MARKDOWN_PIECES = [
    "`",
    "``",
    "```",
    "````",
    "`````",
    "``````",
    "a",
    "b c",
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "\n\r",
    "\x0b",
    "\x0c",
    "\x85",
    "\u2028",
    "\u2029",
    "\xa0",
    "#",
    "---",
    "- ",
    "[x]",
    "\u4e2d\u6587",
    "\U0001f600",
    "e\u0301",
]


def markdown_text() -> str:
    count = rng.randint(0, 9)
    return "".join(rng.choice(MARKDOWN_PIECES) for _ in range(count))


def mutate(text: str, alphabet: list[str]) -> str:
    chars = list(text)
    for _ in range(rng.randint(1, 2)):
        op = rng.choice(["del", "ins", "sub", "dup"])
        pos = rng.randint(0, max(len(chars) - 1, 0))
        if op == "del" and chars:
            del chars[pos]
        elif op == "ins":
            chars.insert(pos, rng.choice(alphabet))
        elif op == "sub" and chars:
            chars[pos] = rng.choice(alphabet)
        elif op == "dup" and chars:
            chars.insert(pos, chars[pos])
    return "".join(chars)


def task_id_cases() -> list[str]:
    fixed = [
        ".",
        "..",
        "...",
        ".a",
        "a.",
        "/",
        "a/b",
        "/a",
        "a/",
        "../x",
        "x/..",
        "\\",
        "a\\b",
        "",
        " ",
        "abc",
        "task-1",
        "a b",
        "\u4efb\u52a1-1",
        "\U0001f600",
        "\xe9",
        "\u0301",
        "%2F",
        "%00",
        "\x00",
        "\x1f",
        "\u3000",
        "\x7f",
        "\x80",
        "\x85",
        "\x9f",
        "\xa0",
        "\xa1",
        "\u2028",
        "\u200b",
        "\ufeff",
        "a\tb",
        "a\nb",
        "a\rb",
        "a/\x00",
        "\x00/",
        "..\x00",
        "\x7f" + "x" * 600,
    ]
    long_ids = []
    for unit in ["x", "\xe9", "\u4e2d", "\U0001f600", "a\u0301"]:
        for count in (255, 256, 510, 511, 512, 513, 514, 1024):
            long_ids.append(unit * count)
    for tail in ["\x00", "/", "\x7f", "\x9f", " ", "\u2028"]:
        long_ids.append("x" * 513 + tail)
        long_ids.append("x" * 512 + tail)
        long_ids.append(tail + "x" * 600)
    made = []
    for _ in range(900):
        length = rng.randint(0, 14)
        made.append("".join(rng.choice(TRICKY_CHARS) for _ in range(length)))
    return fixed + long_ids + made


def fence_cases() -> list[str]:
    fixed = [
        "",
        "`",
        "``",
        "```",
        "````",
        "`````",
        " ",
        "  ",
        "`a",
        "a`",
        " a",
        "a ",
        "` `",
        " ` ",
        "a`b",
        "a``b`c",
        "```` x ````",
        "a\nb",
        "``\n``",
        "`" * 50,
        "```x" + "`" * 7,
        "\u00a0`",
        "`\u00a0",
        "\t`",
        "`\t",
    ]
    return fixed + [markdown_text() for _ in range(1200)]


def list_item_cases() -> list[tuple[str, str]]:
    markers = ["[x]", "[ ]", "[x]", "[ ]", "", "x", "`", "a\nb"]
    fixed = [
        "plain",
        "",
        "a\nb",
        "a\r\nb",
        "a\rb",
        "a\n\rb",
        "a\r\r\nb",
        "\n",
        "\r\n",
        "\r",
        "\n\n\n",
        "\r\n\r\n",
        "# heading\n---\n````",
        "line\u2028two\u2029three\x85four\x0bfive\x0csix",
        "\u4e2d\u6587\nsecond",
    ]
    out = [(rng.choice(markers), text) for text in fixed]
    out += [(rng.choice(markers), markdown_text()) for _ in range(1200)]
    return out


TRUE_WORDS = ["true", "1", "yes", "on"]
FALSE_WORDS = ["false", "0", "no", "off"]
OTHER_WORDS = [
    "",
    "  ",
    "truee",
    "tru",
    "t",
    "y",
    "n",
    "yes please",
    "ye s",
    "no0",
    "00",
    "01",
    "1.0",
    "-1",
    "2",
    "enabled",
    "disabled",
    "none",
    "null",
    "TRUE\x00",
    "\uff34\uff32\uff35\uff25",
    "\u0661",
    "\u2460",
    "on\u200b",
    "o n",
    "of f",
    "\u017fo",
    "\u212a",
    "\u0130",
]


def bool_cases() -> list[str | None]:
    out: list[str | None] = [None, *TRUE_WORDS, *FALSE_WORDS, *OTHER_WORDS]
    for word in TRUE_WORDS + FALSE_WORDS:
        for _ in range(12):
            out.append(padded(rng, case_mix(rng, word)))
    for space in SPACES:
        out.append(space + "true" + space)
        out.append(space + "off")
        out.append("1" + space)
    for _ in range(150):
        out.append(padded(rng, case_mix(rng, rng.choice(OTHER_WORDS) or "x")))
    return out


SINCE_TEXTS = [
    "2024-01-15T00:00:00Z",
    "2024-01-15T00:00:00+00:00",
    "2024-01-15T08:00:00+08:00",
    "2024-01-15T00:00:00-05:00",
    "2024-01-15T00:00:00",
    "2024-01-15",
    "2024-01-15 00:00:00",
    "2024-01-15T00:00:00.123456Z",
    "2024-01-15T00:00:00.5Z",
    "2024-01-15T00:00:00.123456789Z",
    "2024-01-15T00:00:00,5Z",
    "20240115",
    "20240115T000000Z",
    "2024-W03-1",
    "2024-W03-1T05:06:07Z",
    "2024-01-15T00:00Z",
    "2024-01-15T00Z",
    # The helper turns a trailing Z into +00:00 before it parses, and Python takes any one
    # character as the separator after a date. So a date and a Z parse, although Python refuses
    # the same text with the Z left on.
    "2024-01-15Z",
    "20240115Z",
    "2024-W03-1Z",
    "2024-W03Z",
    "2024W031Z",
    "0001-01-01Z",
    "9999-12-31Z",
    "2024-01-15 Z",
    "2024-01-15TZ",
    "2024-01-15T00:00:00+05:00Z",
    "2024-01-15T00:00:00-Z",
    "2024-01-15T00:00:00+0530",
    "2024-01-15T00:00:00+05",
    "2024-01-15T00:00:00+05:30:15",
    "2024-01-15T00:00:00+05:30:15.25",
    "0001-01-01T00:00:00Z",
    "0001-01-01T00:00:00",
    "9999-12-31T23:59:59.999999Z",
    "2024-02-29T12:00:00Z",
    "2023-02-29T12:00:00Z",
    "2024-13-01",
    "2024-01-32",
    "2024-01-15T24:00:00Z",
    "2024-01-15T23:60:00Z",
    "2024-01-15T23:59:60Z",
    "2024-01-15t00:00:00z",
    "2024-01-15T00:00:00ZZ",
    "2024-01-15T00:00:00Z+00:00",
    "2024-01-15T00:00:00 +00:00",
    "2024-01-15T00:00:00+24:00",
    "2024-01-15T00:00:00+23:59",
    "2024-01-15T00:00:00-23:59",
    "Z",
    "z",
    "now",
    "yesterday",
    "1705276800",
    "1705276800.5",
    "2024",
    "2024-01",
    "T00:00:00Z",
    "\uff12\uff10\uff12\uff14-01-15",
    "2024-01-15T00:00:00\u0396",
    "2024-01-15T\uff10\uff10:00:00Z",
]


def valid_since() -> str:
    year = rng.choice([1, 1970, 1999, 2024, 2038, 9999])
    month = rng.randint(1, 12)
    day = rng.randint(1, 28)
    date = rng.choice(
        [
            f"{year:04d}-{month:02d}-{day:02d}",
            f"{year:04d}{month:02d}{day:02d}",
            f"{year:04d}-W{rng.randint(1, 52):02d}-{rng.randint(1, 7)}",
        ]
    )
    if rng.random() < 0.15:
        return date
    hour, minute, second = rng.randint(0, 23), rng.randint(0, 59), rng.randint(0, 59)
    fraction = rng.choice(
        [
            "",
            "",
            f".{rng.randint(0, 999999)}",
            f",{rng.randint(0, 9)}",
            ".5",
            f".{rng.randint(0, 999):03d}",
            f".{rng.randint(0, 999999999):09d}",
        ]
    )
    clock = rng.choice(
        [
            f"{hour:02d}",
            f"{hour:02d}:{minute:02d}",
            f"{hour:02d}:{minute:02d}:{second:02d}{fraction}",
            f"{hour:02d}{minute:02d}",
            f"{hour:02d}{minute:02d}{second:02d}{fraction}",
        ]
    )
    separator = rng.choice(["T", "T", "T", " ", "t", "_"])
    zone = rng.choice(
        [
            "",
            "Z",
            "Z",
            "+00:00",
            "-05:00",
            "+08:00",
            "+0530",
            "+05",
            "-03:30:15",
            "+14:00",
        ]
    )
    return f"{date}{separator}{clock}{zone}"


def since_cases() -> list[str | None]:
    out: list[str | None] = [None, "", " ", "\t\n", "\xa0", "\x85", "\x1f", "Z ", " Z"]
    alphabet = [*"0123456789-:TZ+. ", "\u0660", "z", "\x00", "\u2028"]
    for text in SINCE_TEXTS:
        out.append(text)
        out.append(padded(rng, text))
    valid = [valid_since() for _ in range(600)]
    out += valid
    out += [padded(rng, text) for text in valid[:300]]
    out += [mutate(text, alphabet) for text in valid]
    out += [mutate(rng.choice(SINCE_TEXTS), alphabet) for _ in range(400)]
    return out


def moment() -> datetime:
    zone = rng.choice(
        [
            UTC,
            timezone(timedelta(0)),
            timezone(timedelta(hours=8)),
            timezone(timedelta(hours=-5)),
            timezone(timedelta(hours=5, minutes=30)),
            timezone(timedelta(hours=-3, minutes=-30, seconds=-15)),
        ]
    )
    base = datetime(2024, 1, 15, 12, 0, 0, tzinfo=UTC)
    shift = timedelta(
        seconds=rng.choice([-3600, -61, -1, 0, 0, 1, 61, 3600]),
        microseconds=rng.choice([-1, 0, 0, 0, 1, 500000]),
    )
    return (base + shift).astimezone(zone)


def modified_cases() -> list[list[Any]]:
    out = []
    for _ in range(1500):
        created = moment()
        completed = moment() if rng.random() < 0.5 else None
        since_text = (
            moment().isoformat() if rng.random() < 0.9 else "2024-01-15T12:00:00"
        )
        if rng.random() < 0.3:
            # The same instant as a creation or a completion, written with another offset.
            pick = created if completed is None or rng.random() < 0.5 else completed
            since_text = pick.astimezone(
                timezone(timedelta(hours=rng.randint(-9, 9)))
            ).isoformat()
        since, error = routes._parse_since_iso(since_text)
        assert error is None and since is not None, since_text
        task = SimpleNamespace(created_at=created, completed_at=completed)
        out.append(
            [
                created.isoformat(),
                None if completed is None else completed.isoformat(),
                since.isoformat(),
                routes._task_modified_since(task, since),
            ]
        )
    return out


IMAGE_KEYS = [
    "data",
    "filename",
    "size",
    "content_type",
    "mime_type",
    "mimeType",
    "name",
]


def image() -> Any:
    kind = rng.random()
    if kind < 0.12:
        return rng.choice([None, 1, "text", [1, 2], True, 2.5, []])
    entry: dict[str, Any] = {}
    keys = rng.sample(IMAGE_KEYS, rng.randint(0, len(IMAGE_KEYS)))
    for key in keys:
        entry[key] = rng.choice(
            ["AAAA", "", None, 12, 1.5, True, ["x"], {"data": "inner"}, "image/png"]
        )
    if rng.random() < 0.2:
        entry["nested"] = {"data": "kept", "list": [{"data": "kept too"}]}
    return entry


def result() -> Any:
    keys: list[str] = [
        "user_input",
        "selected_options",
        "images",
        "auto_resubmit",
        "other",
    ]
    rng.shuffle(keys)
    body: dict[str, Any] = {}
    for key in keys:
        if rng.random() < 0.15:
            continue
        if key == "images":
            kind = rng.random()
            if kind < 0.7:
                body[key] = [image() for _ in range(rng.randint(0, 4))]
            else:
                body[key] = rng.choice(["oops", None, 3, {"data": "x"}, True, 1.5])
        elif key == "user_input":
            body[key] = rng.choice(
                ["looks good", "", "\u4e2d\u6587 \U0001f600", "a\nb"]
            )
        elif key == "selected_options":
            body[key] = rng.choice([[], ["a"], ["a", "b"]])
        elif key == "auto_resubmit":
            body[key] = rng.choice([True, False])
        else:
            body[key] = rng.choice([1, 2.5, None, "z", {"k": [1, {"data": "d"}]}])
    if rng.random() < 0.2:
        body["images_stripped"] = rng.choice([False, "old", None])
    return body


def strip_cases() -> list[list[Any]]:
    inputs: list[Any] = [
        None,
        {},
        {"images": []},
        {"images": "oops"},
        {"images": None},
        {"images": [{"data": "x", "filename": "a.png"}]},
        {"images": [1, "s", None, [1], {"data": "d"}, {}]},
        {"a": 1, "images": [{"data": "x"}], "z": 2},
        {"images_stripped": False, "images": [{"data": "x"}]},
        {"images": [{"data": "x"}], "images_stripped": "old", "last": 1},
        {
            "user_input": "hi",
            "selected_options": [],
            "images": [{"data": "x", "size": 1}],
        },
        {"images": [{"data": None}, {"data": ""}, {"Data": "kept"}]},
    ]
    inputs += [result() for _ in range(700)]
    out = []
    for value in inputs:
        for include in (True, False):
            before = json.dumps(value)
            answer = routes._strip_images_from_result(value, include)
            assert json.dumps(value) == before, "the input must not change"
            out.append([value, include, answer, answer is value])
    return out


FLOATS = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    1.5,
    0.1,
    0.5,
    100.0,
    1e15,
    1e16,
    1e17,
    123456789012345678.0,
    1e-4,
    1e-5,
    1e22,
    1e300,
    5e-324,
    1.7976931348623157e308,
    0.30000000000000004,
    2.5e-7,
    1700000000.123456,
    1700000000.0,
    12345.678e10,
    -2.5e-10,
]
INTS = [
    0,
    1,
    -1,
    7,
    255,
    2**31,
    -(2**31),
    2**53,
    2**53 + 1,
    10**15,
    12345678901234,
    2**63 - 1,
    -(2**63),
]
KEYS = [
    "a",
    "b",
    "key",
    "",
    " ",
    "\u4e2d",
    "\U0001f600",
    'q"uote',
    "back\\slash",
    "line\nbreak",
    "tab\t",
    "\x00",
    "\x1f",
    "\x7f",
    "\u2028",
    "\xe9",
    "images",
    "data",
]


def json_string() -> str:
    length = rng.randint(0, 10)
    return "".join(rng.choice(TRICKY_CHARS) for _ in range(length))


def json_value(depth: int = 0) -> Any:
    kinds = ["null", "bool", "int", "float", "str", "str"]
    if depth < 4:
        kinds += ["list", "dict", "list", "dict"]
    kind = rng.choice(kinds)
    if kind == "null":
        return None
    if kind == "bool":
        return rng.choice([True, False])
    if kind == "int":
        return rng.choice(INTS)
    if kind == "float":
        if rng.random() < 0.6:
            return rng.choice(FLOATS)
        return rng.uniform(-1, 1) * 10 ** rng.randint(-12, 22)
    if kind == "str":
        return json_string()
    if kind == "list":
        return [json_value(depth + 1) for _ in range(rng.randint(0, 4))]
    keys = rng.sample(KEYS, rng.randint(0, 5))
    return {key: json_value(depth + 1) for key in keys}


def dumps_cases() -> list[list[Any]]:
    values: list[Any] = [
        None,
        True,
        False,
        0,
        -0.0,
        1.0,
        "",
        "plain",
        [],
        {},
        [[]],
        [{}],
        {"a": []},
        {"a": {}},
        {"a": [1, 2, {"b": [3, []]}], "c": None},
        {"success": True, "schema_version": 1, "tasks": [], "stats": {"total": 0}},
        "\u4e2d\u6587 \U0001f600 \x7f \u2028",
        'a"b\\c\nd\re\tf\bg\fh\x01i',
    ]
    values += [json_value() for _ in range(900)]
    return [
        [value, json.dumps(value, ensure_ascii=False, indent=2)] for value in values
    ]


def cut_cases() -> list[list[Any]]:
    units = [
        "x",
        "\u4e2d",
        "\U0001f600",
        "e\u0301",
        "\U0001f468\u200d\U0001f469\u200d\U0001f467",
        "\n",
    ]
    out = []
    for unit in units:
        for count in (0, 1, 33, 99, 100, 101, 150, 300):
            text = unit * count
            out.append([text, text[:100]])
    for _ in range(200):
        text = "".join(rng.choice(units) for _ in range(rng.randint(0, 140)))
        out.append([text, text[:100]])
    return out


task_ids = [[text, routes._task_id_unusable_reason(text)] for text in task_id_cases()]
fences = [
    [
        text,
        routes._longest_backtick_run(text),
        routes._markdown_fence(text),
        routes._markdown_code_span(text),
    ]
    for text in fence_cases()
]
list_items = [
    [marker, text, routes._markdown_list_item(marker, text)]
    for marker, text in list_item_cases()
]
bools = [
    [raw, default, routes._parse_bool_query(raw, default=default)]
    for raw in bool_cases()
    for default in (True, False)
]
since = []
for raw in since_cases():
    parsed, error = routes._parse_since_iso(raw)
    since.append([raw, None if parsed is None else parsed.isoformat(), error])
data = {
    "task_ids": task_ids,
    "fences": fences,
    "list_items": list_items,
    "bools": bools,
    "since": since,
    "modified": modified_cases(),
    "strip": strip_cases(),
    "dumps": dumps_cases(),
    "cuts": cut_cases(),
}
print({name: len(rows) for name, rows in data.items()}, file=sys.stderr)
print(
    "task id reasons:", sorted({row[1] for row in task_ids if row[1]}), file=sys.stderr
)
print(
    "since:",
    sum(1 for row in since if row[1]),
    "parsed,",
    sum(1 for row in since if row[2]),
    "refused",
    file=sys.stderr,
)
write_vectors("tasks_read_helpers", data)
