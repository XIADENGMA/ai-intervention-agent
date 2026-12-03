"""Record vectors for `tests/test_bark_options_r1095.py`: the exact inputs of its tables.

The tests of that file take their inputs from tables (`TABLES`, `UNUSABLE`, `USABLE`,
`HOSTILE_PROMPTS`, `LONGEST_OTHERS`) and from calls of its own `push` helper. This recorder
imports the file and runs the same inputs, so the vector holds what the Python tests hold. The
Rust replay is `tests/vectors_gap_notify_bark.rs`.

Numbers that JSON cannot carry (infinity, NaN, an integer of 400 digits) are written as
`{"$number": "inf" | "-inf" | "nan"}` and `{"$int": "<digits>"}`.

Run from the repository root:

    PYTHONPATH=src:. python tools/golden/vectors/gap_notify_bark.py
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[3]))

from _util import isolate_config, write_vectors

isolate_config()

import tests.test_bark_options_r1095 as t  # noqa: E402
from ai_intervention_agent import bark_options as b  # noqa: E402

INT_LIMIT = 2**63


def enc(value: Any) -> Any:
    """A value of a table as JSON can carry it."""
    if value is None or isinstance(value, bool | str):
        return value
    if isinstance(value, float):
        if value != value:
            return {"$number": "nan"}
        if value in (t.INF, -t.INF):
            return {"$number": "inf" if value > 0 else "-inf"}
        return value
    if isinstance(value, int):
        return value if abs(value) < INT_LIMIT else {"$int": str(value)}
    if isinstance(value, list | tuple):
        return [enc(item) for item in value]
    if isinstance(value, dict):
        return {key: enc(item) for key, item in value.items()}
    raise TypeError(type(value))


def has_tag(value: Any) -> bool:
    if isinstance(value, dict):
        return (
            "$number" in value or "$int" in value or any(map(has_tag, value.values()))
        )
    if isinstance(value, list):
        return any(map(has_tag, value))
    return False


data: dict[str, Any] = {}

# A. The normalisers: one case per row of the tables, and what the tests derive from a row.
table = []
for key, (normalize, rows) in t.TABLES.items():
    assert b.BARK_OPTION_NORMALIZERS[key] is normalize
    for value, expected in rows:
        out = normalize(value)
        assert out == expected
        assert type(out) is type(expected)
        assert normalize(expected) == expected
        table.append({"key": key, "in": enc(value), "out": out})
data["table"] = table
data["keys"] = {
    "tables": sorted(t.TABLES),
    "normalizers": sorted(b.BARK_OPTION_NORMALIZERS),
    "defaults": dict(b.BARK_OPTION_DEFAULTS),
    "levels": list(b.BARK_LEVELS),
    "archive_modes": list(b.BARK_ARCHIVE_MODES),
}
data["default_fixed_point"] = [
    {"key": key, "default": default, "out": b.BARK_OPTION_NORMALIZERS[key](default)}
    for key, default in b.BARK_OPTION_DEFAULTS.items()
]

# B. What a REST caller may send.
unusable = []
non_json = []
for kind, rows in (("unusable", t.UNUSABLE), ("usable", t.USABLE)):
    for values in rows:
        out = b.unusable_option_fields(values)
        assert out == (list(values) if kind == "unusable" else [])
        case = {"kind": kind, "in": enc(values), "out": out}
        (non_json if has_tag(case["in"]) else unusable).append(case)
for kind, values in (
    ("defaults", dict(b.BARK_OPTION_DEFAULTS)),
    ("order", {"bark_volume": [1], "bark_level": "ok?", "bark_call": "yes"}),
    ("not_options", {"bark_url": 5, "enabled": []}),
):
    unusable.append(
        {"kind": kind, "in": values, "out": b.unusable_option_fields(values)}
    )
data["unusable"] = unusable
data["unusable_non_json"] = non_json

file_rule = []
for key in ("bark_level", "bark_is_archive", "bark_sound", "bark_image"):
    for value, _ in t.TABLES[key][1]:
        if not isinstance(value, str):
            continue
        normalized = b.BARK_OPTION_NORMALIZERS[key](value)
        gave_up = normalized == b.BARK_OPTION_DEFAULTS[
            key
        ] and value.strip().lower() not in {"", b.BARK_OPTION_DEFAULTS[key].lower()}
        listed = key in b.unusable_option_fields({key: value})
        assert listed == gave_up
        file_rule.append(
            {"key": key, "in": value, "listed": listed, "normalized": normalized}
        )
data["file_rule"] = file_rule


# C. The settings of a config, read raw.
class Raw:
    """A duck-typed configuration, as `payload_options` reads it."""

    def __init__(self, **settings: Any) -> None:
        for name, value in settings.items():
            setattr(self, name, value)


unreadable = {
    "bark_level": 7,
    "bark_volume": "loud",
    "bark_sound": "a b",
    "bark_call": "maybe",
    "bark_group": ["a"],
    "bark_is_archive": "perhaps",
    "bark_ttl": [1],
    "bark_subtitle": None,
    "bark_image": "ftp://x.test/a.png",
    "bark_markdown": [],
}
data["payload"] = [
    {"name": name, "config": config, "out": b.payload_options(Raw(**config))}
    for name, config in (
        ("no options", {}),
        ("defaults", dict(b.BARK_OPTION_DEFAULTS)),
        ("group", {"bark_group": "g"}),
        ("unreadable", unreadable),
    )
]


BASE = {"title": "Title", "body": "Message", "device_key": "KEY"}
WIRE_TYPES = {"str": str, "int": int}


def extras_of(body: dict[str, Any]) -> dict[str, Any]:
    return t.extras(body)


def verify(body: dict[str, Any], metadata: dict[str, Any], expect: dict[str, Any]):
    """The assertions of the Python tests on one body. The Rust replay makes the same ones."""
    for key, value in expect.get("has", {}).items():
        assert body[key] == value, key
    for key in expect.get("absent", []):
        assert key not in body, key
    if "extras" in expect:
        assert extras_of(body) == expect["extras"]
    if "extras_keys" in expect:
        assert set(extras_of(body)) == set(expect["extras_keys"])
    if expect.get("base"):
        assert {key: body[key] for key in t.BASE_FIELDS} == BASE
    for key, kind in expect.get("types", {}).items():
        assert type(body[key]) is WIRE_TYPES[kind], key
    if "markdown_prefix" in expect:
        assert body["markdown"].startswith(expect["markdown_prefix"])
    for key, tail in expect.get("suffix", {}).items():
        assert body[key].endswith(tail), key
    full = metadata.get(b.BARK_FULL_MESSAGE_KEY, "")
    for check in expect.get("checks", []):
        if check == "has_markdown":
            assert "markdown" in body
        elif check == "fits_apns":
            assert t.apns_payload_size(body) <= t.APNS_LIMIT
        elif check == "fills_budget":
            assert (
                b.BARK_PAYLOAD_BUDGET - 16
                < t.budget_size(body)
                <= (b.BARK_PAYLOAD_BUDGET)
            )
        elif check == "markdown_is_prompt_start":
            markdown = body["markdown"]
            kept = markdown[:-1] if markdown.endswith("\u2026") else markdown
            assert full.strip().startswith(kept)
            assert markdown == full.strip() or markdown.endswith("\u2026")
        elif check == "markdown_whole_chars":
            markdown = body["markdown"]
            assert markdown.endswith("\u2026")
            assert set(markdown[:-1]) == {full[0]}
        else:
            raise AssertionError(check)


def entry(
    name: str,
    settings: dict[str, Any],
    *,
    metadata: dict[str, Any] | None = None,
    message: str = "Message",
    title: str = "Title",
    expect: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """One push of the provider, with the body that the baseline posts."""
    metadata = {"task_id": "t1"} if metadata is None else metadata
    out = t.push(settings, metadata=metadata, message=message, title=title)
    verify(out, metadata, expect or {})
    return {
        "name": name,
        "settings": settings,
        "metadata": metadata,
        "message": message,
        "title": title,
        "expect": expect or {},
        "out": out,
    }


def prompt_entry(
    name: str,
    prompt: str,
    settings: dict[str, Any] | None = None,
    expect: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """A push of `push_with_markdown`: the full prompt rides in the metadata."""
    settings = {"bark_markdown": True, **(settings or {})}
    metadata = {
        "task_id": "t1",
        b.BARK_FULL_MESSAGE_KEY: prompt[: b.BARK_FULL_MESSAGE_MAX],
    }
    result = entry(
        name, settings, metadata=metadata, message=t.summary_of(prompt), expect=expect
    )
    assert result["out"] == t.push_with_markdown(prompt, settings)
    return result


pushes: list[dict[str, Any]] = []
add = pushes.append

# C. What the provider sends.
defaults_push = entry("defaults", {}, expect={"extras": {}, "base": True})
add(defaults_push)
data["defaults_raw"] = json.dumps(defaults_push["out"], separators=(",", ":"))
assert data["defaults_raw"] == '{"title":"Title","body":"Message","device_key":"KEY"}'
add(entry("defaults as settings", dict(b.BARK_OPTION_DEFAULTS)))
assert pushes[-1]["out"] == defaults_push["out"]
for key, default in b.BARK_OPTION_DEFAULTS.items():
    add(
        entry(
            f"default adds nothing: {key}",
            {key: default},
            expect={"extras": {}, "base": True},
        )
    )
adds = [
    ({"bark_level": "active"}, {"level": "active"}),
    ({"bark_level": "timeSensitive"}, {"level": "timeSensitive"}),
    ({"bark_level": "passive"}, {"level": "passive"}),
    ({"bark_level": "critical"}, {"level": "critical", "volume": "5"}),
    (
        {"bark_level": "critical", "bark_volume": 9},
        {"level": "critical", "volume": "9"},
    ),
    (
        {"bark_level": "critical", "bark_volume": 0},
        {"level": "critical", "volume": "0"},
    ),
    ({"bark_volume": 9}, {}),
    ({"bark_level": "passive", "bark_volume": 9}, {"level": "passive"}),
    ({"bark_sound": "minuet"}, {"sound": "minuet"}),
    ({"bark_call": True}, {"call": "1"}),
    ({"bark_group": "aiia"}, {"group": "aiia"}),
    ({"bark_is_archive": "always"}, {"isArchive": "1"}),
    ({"bark_is_archive": "never"}, {"isArchive": "0"}),
    ({"bark_ttl": 3600}, {"ttl": 3600}),
    ({"bark_subtitle": "under the title"}, {"subtitle": "under the title"}),
    (
        {"bark_image": "https://img.test/a.png"},
        {"image": "https://img.test/a.png"},
    ),
]
for settings, expected in adds:
    add(
        entry(
            "adds its own parameter",
            settings,
            expect={"extras": expected, "base": True},
        )
    )
add(
    entry(
        "wire types",
        {
            "bark_level": "critical",
            "bark_volume": 7,
            "bark_call": True,
            "bark_is_archive": "never",
            "bark_ttl": 60,
        },
        expect={
            "types": {
                "level": "str",
                "volume": "str",
                "call": "str",
                "isArchive": "str",
                "ttl": "int",
            },
            "has": {"volume": "7"},
        },
    )
)
add(
    entry(
        "every setting at once",
        {
            "bark_level": "critical",
            "bark_volume": 8,
            "bark_sound": "minuet",
            "bark_call": True,
            "bark_group": "aiia",
            "bark_is_archive": "always",
            "bark_ttl": 86400,
            "bark_subtitle": "sub",
            "bark_image": "https://img.test/a.png",
            "bark_markdown": True,
        },
        message="short",
        expect={
            "extras_keys": [
                "level",
                "volume",
                "sound",
                "call",
                "group",
                "isArchive",
                "ttl",
                "subtitle",
                "image",
                "markdown",
            ],
            "has": {"markdown": "short"},
        },
    )
)

# The event may still ask for itself.
for name, settings, metadata, expect in (
    (
        "event group",
        {"bark_group": "from-config"},
        {"task_id": "t", "group": "from-event"},
        {"has": {"group": "from-event"}},
    ),
    (
        "event sound",
        {"bark_sound": "minuet"},
        {"sound": "bell"},
        {"has": {"sound": "bell"}},
    ),
    (
        "event archive",
        {"bark_is_archive": "always"},
        {"isArchive": "0"},
        {"has": {"isArchive": "0"}},
    ),
    (
        "event leaves a setting",
        {"bark_group": "aiia", "bark_sound": "minuet"},
        {"sound": "bell"},
        {"has": {"group": "aiia", "sound": "bell"}},
    ),
    (
        "event raises the level",
        {"bark_level": "active", "bark_volume": 9},
        {"level": "critical"},
        {"has": {"level": "critical", "volume": "9"}},
    ),
    (
        "event lowers the level",
        {"bark_level": "critical", "bark_volume": 9},
        {"level": "passive"},
        {"has": {"level": "passive"}, "absent": ["volume"]},
    ),
    (
        "event critical with defaults",
        {},
        {"level": "critical"},
        {"has": {"level": "critical", "volume": "5"}},
    ),
    (
        "event level in another spelling",
        {"bark_volume": 9},
        {"level": "Critical"},
        {"absent": ["volume"]},
    ),
    (
        "event names the provider keeps",
        {"bark_group": "aiia"},
        {"title": "x", "body": "x", "device_key": "x", "ttl": 5},
        {"base": True, "absent": ["ttl"]},
    ),
):
    add(entry(name, settings, metadata=metadata, expect=expect))

# D. The size of the push.
ALONE = ["has_markdown", "fits_apns", "fills_budget", "markdown_is_prompt_start"]
for name, prompt in sorted(t.HOSTILE_PROMPTS.items()):
    add(prompt_entry(f"hostile alone: {name}", prompt, expect={"checks": ALONE}))
    add(
        prompt_entry(
            f"hostile with the longest others: {name}",
            prompt,
            t.LONGEST_OTHERS,
            expect={"checks": ["fits_apns", "fills_budget"]},
        )
    )
add(prompt_entry("go six bytes: a", "a" * 6000))
add(prompt_entry("go six bytes: <", "<" * 6000))
add(prompt_entry("group counts twice: without", "x" * 6000))
add(
    prompt_entry(
        "group counts twice: with",
        "x" * 6000,
        {"bark_group": "<" * 100},
        expect={"checks": ["fits_apns"]},
    )
)
add(
    prompt_entry(
        "no room for it",
        "x" * 6000,
        {
            "bark_image": "https://img.test/" + "a" * 2000,
            "bark_subtitle": "<" * 100,
            "bark_group": "<" * 100,
        },
        expect={
            "absent": ["markdown"],
            "suffix": {"image": "a" * 2000},
            "has": {"body": t.summary_of("x" * 6000)},
        },
    )
)
whole = "# Title\n\nPlease **review** `a < b && c > d`.\n"
add(
    prompt_entry(
        "whole prompt that fits",
        whole,
        expect={"has": {"markdown": whole.strip(), "body": whole.strip()}},
    )
)
for unit in ("\u4f60", "\U0001f600", "\u00e9"):
    add(
        prompt_entry(
            f"cut keeps characters whole: {unit}",
            unit * 6000,
            expect={"checks": ["markdown_whole_chars"]},
        )
    )

# A lone surrogate is U+FFFD by the time a Rust string holds the text, so the input is written
# with the replacement and the baseline is checked to give the same push for both spellings.
lone = entry(
    "lone surrogate",
    {"bark_markdown": True},
    metadata={"task_id": "t", b.BARK_FULL_MESSAGE_KEY: "ab\ud800cd" + "x" * 5000},
)
assert lone["out"]["markdown"].startswith("ab\ufffdcd")
replaced = entry(
    "lone surrogate",
    {"bark_markdown": True},
    metadata={"task_id": "t", b.BARK_FULL_MESSAGE_KEY: "ab\ufffdcd" + "x" * 5000},
    expect={"markdown_prefix": "ab\ufffdcd"},
)
assert replaced["out"] == lone["out"]
add(replaced)

# No setting is dead: each alternative moves the push, and the reference is the push without it.
for key in sorted(b.BARK_OPTION_DEFAULTS):
    metadata = {"task_id": "t", b.BARK_FULL_MESSAGE_KEY: "the full prompt"}
    reference = {"bark_level": "critical"} if key == "bark_volume" else {}
    alternative = t.TestTheKeysAreOneList.ALTERNATIVES[key]
    changed = entry(f"alternative: {key}", alternative, metadata=metadata)
    base = entry(f"reference: {key}", reference, metadata=metadata)
    assert changed["out"] != base["out"]
    add(changed)
    add(base)
data["push"] = pushes
assert set(t.TestTheKeysAreOneList.ALTERNATIVES) == set(b.BARK_OPTION_DEFAULTS)

# The sweep of the image address: the markdown is sent when the summary fits in what is left.
sweep = []
cls = t.TestThePushFitsWhatAppleAccepts
for crowd, extra in sorted(cls.CROWDED.items()):
    lengths = list(range(15, 2049, 25))
    results = [cls.sent_and_room(extra, length) for length in lengths]
    for length, (sent, room) in zip(lengths, results, strict=True):
        assert sent == (room >= cls.SUMMARY_BYTES)
        sweep.append(
            {
                "crowd": crowd,
                "extra": extra,
                "length": length,
                "sent": sent,
                "room": room,
                "kind": "sweep",
            }
        )
    _, room = cls.sent_and_room(extra, 15)
    at_point = 15 + room - cls.SUMMARY_BYTES
    for length, want_room, want_sent in (
        (at_point - 1, cls.SUMMARY_BYTES + 1, True),
        (at_point, cls.SUMMARY_BYTES, True),
        (at_point + 1, cls.SUMMARY_BYTES - 1, False),
    ):
        sent, room = cls.sent_and_room(extra, length)
        assert (sent, room) == (want_sent, want_room)
        sweep.append(
            {
                "crowd": crowd,
                "extra": extra,
                "length": length,
                "sent": sent,
                "room": room,
                "kind": "boundary",
            }
        )
data["sweep"] = sweep
data["summary_bytes"] = cls.SUMMARY_BYTES

# The chinese prompt with an image address of growing length.
images = []
for image_length in range(0, 2049, 64):
    settings = {"bark_image": "https://i.test/" + "a" * max(image_length - 15, 0)}
    body = t.push_with_markdown(t.HOSTILE_PROMPTS["chinese"], settings)
    if "markdown" in body:
        assert t.utf8(body["markdown"]) >= t.utf8(body["body"])
        assert t.apns_payload_size(body) <= t.APNS_LIMIT
    images.append({"image_length": image_length, "settings": settings, "out": body})
data["image_sweep"] = images

# TestFitToBytes.
fit = []
fit_text = '<>&\n"\\你😀\u2028\u2029x' * 500
for text, limits in (
    ("hello", (100,)),
    ("a" * 10, (10,)),
    ("a" * 11, (10,)),
    ("abc", (0,)),
    (fit_text, (1, 2, 3, 5, 7, 11, 50, 333, 1000)),
    ("ab<c" * 200, (10, 40, 123, 500)),
):
    for limit in limits:
        fit.append({"text": text, "limit": limit, "out": b.fit_to_bytes(text, limit)})
assert b.fit_to_bytes("abc", -5) == ""
data["fit"] = fit

data["constants"] = {
    "apns_limit": t.APNS_LIMIT,
    "budget": b.BARK_PAYLOAD_BUDGET,
    "full_message_max": b.BARK_FULL_MESSAGE_MAX,
}

write_vectors("gap_notify_bark", data)
