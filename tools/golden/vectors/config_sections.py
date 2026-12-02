"""Record vectors for the section models of `shared_types.py` and `ConfigManager._validate_section`.

Every field of every section gets values of every JSON type. One field of each kind of rule gets
many more: the limits of a number, numbers as text, odd strings. A second set has whole sections
with random keys, unknown keys and a random order.
"""

from __future__ import annotations

import logging
import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, numeric_strings, tricky_strings, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from pydantic import ValidationError  # noqa: E402

from ai_intervention_agent import shared_types as st  # noqa: E402
from ai_intervention_agent.config_manager import ConfigManager  # noqa: E402

BASE: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    2,
    3,
    5,
    8,
    10,
    11,
    60,
    61,
    100,
    101,
    240,
    600,
    601,
    3600,
    3601,
    7200,
    7201,
    65535,
    65536,
    600000,
    600001,
    2**31,
    2**40,
    2**53,
    2**62,
    -(2**31),
    -(2**62),
    0.0,
    -0.0,
    0.5,
    1.0,
    1.5,
    -1.5,
    59.9,
    60.0,
    60.1,
    3.7,
    -3.7,
    1e10,
    1e300,
    -1e300,
    5e-324,
    1e-10,
    "",
    " ",
    "\t",
    "0",
    "1",
    "-1",
    "2",
    "5",
    "7.9",
    " 7 ",
    "+3",
    "1e1",
    "1_0",
    "1__0",
    "_1",
    "1_",
    "١٢",
    "１２",
    "nan",
    "NaN",
    "inf",
    "-inf",
    "Infinity",
    "1e999",
    "99999999999999999999",
    "0x10",
    ".5",
    "5.",
    "abc",
    "true",
    "True",
    "TRUE",
    " yes ",
    "no",
    "Y",
    "n",
    "on",
    "off",
    "t",
    "T",
    "f",
    "F",
    "tru",
    "maybe",
    "auto",
    "AUTO",
    "default",
    "x" * 5,
    "\u3000",
    "a\x00b",
    "😀",
    "😀" * 300,
    [],
    [None],
    [0],
    [1],
    ["a"],
    ["a", 1],
    [[]],
    [{}],
    {},
    {"a": 1},
    {"enabled": True},
]

# One representative field per rule gets these as well.
WIDE: list[Any] = [
    *tricky_strings(21, 120),
    *numeric_strings(random.Random(22), 120),
]

LISTS: list[Any] = [
    ["127.0.0.1"],
    ["10.0.0.0/8", "::1/128"],
    ["a", "b", "a"],
    ["  x  ", " "],
    ["", ""],
    [1, 2],
    [None],
    [["a"]],
    ["a"] * 40,
    [str(i) for i in range(40)],
    ["~", "~/x", "/abs", "rel", "auto", "AUTO", "a" * 1024, "a" * 1025, "a\x00"],
    ["auto", "auto"],
    ["a\\b", "c/d/"],
    {"a": "b"},
    "single",
    "  ",
    "auto",
    5,
    True,
]

RESUBMIT: list[Any] = [
    "escalate",
    "rotate",
    "ESCALATE",
    " Rotate ",
    "rot",
    "round-robin",
    ["a", "b"],
    ["a", " ", "b", 3, None, "a"],
    ["x" * 100001],
    ["y"] * 25,
    [str(i) for i in range(30)],
    "a\nb",
    ["a\nb", "c"],
]

PRESETS: list[Any] = [
    [{"phase": "first", "label": "L", "suffix": "S"}],
    [{"phase": "first"}],
    [{"suffix": "S"}],
    [{"phase": 1, "label": 2, "suffix": 3}],
    [{"phase": "", "label": "", "suffix": ""}],
    [{"phase": "x", "label": "y", "suffix": "z", "extra": "w"}],
    [{"suffix": "S" * 100001}],
    [{"label": "a" * 300, "suffix": "s"}],
    [{}, {"suffix": "s"}],
    [{"suffix": "s"}] * 25,
    [1, "x", None],
    {"phase": "x", "suffix": "y"},
    "text",
]

WORDS: list[Any] = [
    "default",
    "Default",
    "DEFAULT",
    "active",
    "timeSensitive",
    "timesensitive",
    "passive",
    "critical",
    "bad",
    "always",
    "never",
    "Always",
    "bell",
    "my-sound_1.caf",
    "-bad",
    "a" * 64,
    "a" * 65,
    "https://x.test/a.png",
    "HTTP://X.TEST/A",
    "https://",
    "ftp://x",
    "x" * 99,
    "x" * 100,
    "x" * 101,
    31536000,
    31536001,
    99999999999,
    0,
    10,
    11,
]


def unreadable_keys(section: str, raw: dict[str, Any]) -> list[str]:
    """What `ConfigManager._validate_without_unreadable_keys` names, without logging."""
    model = st.SECTION_MODELS.get(section)
    if model is None:
        return []
    try:
        model.model_validate(raw)
    except ValidationError as error:
        return sorted(
            {str(err["loc"][0]) for err in error.errors() if err.get("loc")}
            & raw.keys()
        )
    return []


def run(section: str, raw: Any) -> dict[str, Any]:
    as_dict = raw if isinstance(raw, dict) else {}
    return {
        "in": raw,
        "out": ConfigManager._validate_section(section, raw),
        "unreadable": unreadable_keys(section, as_dict),
    }


# The field that gets WIDE and the extra lists, for each rule.
REPRESENTATIVE = {
    ("notification", "enabled"),
    ("notification", "web_icon"),
    ("notification", "web_timeout"),
    ("notification", "retry_delay"),
    ("notification", "bark_level"),
    ("notification", "bark_volume"),
    ("notification", "bark_sound"),
    ("notification", "bark_call"),
    ("notification", "bark_group"),
    ("notification", "bark_is_archive"),
    ("notification", "bark_ttl"),
    ("notification", "bark_image"),
    ("web_ui", "port"),
    ("web_ui", "http_retry_delay"),
    ("mdns", "enabled"),
    ("network_security", "allowed_networks"),
    ("network_security", "trusted_proxy_hops"),
    ("feedback", "frontend_countdown"),
    ("feedback", "backend_max_wait"),
    ("feedback", "resubmit_followups"),
    ("feedback", "resubmit_mode"),
    ("feedback", "prompt_suffix_presets"),
    ("feedback", "skill_dirs"),
    ("feedback", "local_image_dirs"),
}


def values_for(section: str, field: str) -> list[Any]:
    values = list(BASE)
    if (section, field) not in REPRESENTATIVE:
        return values
    values += WIDE
    values += LISTS
    if section == "feedback":
        values += RESUBMIT + PRESETS
    if section == "notification":
        values += WORDS
    return values


def field_cases() -> list[dict[str, Any]]:
    out = []
    for section, model in st.SECTION_MODELS.items():
        for field in model.model_fields:
            cases = []
            for value in values_for(section, field):
                result = run(section, {field: value})
                cases.append(
                    {
                        "in": value,
                        "out": result["out"][field],
                        "bad": field in result["unreadable"],
                    }
                )
            out.append({"section": section, "field": field, "cases": cases})
    return out


def section_cases() -> list[dict[str, Any]]:
    rng = random.Random(31)
    pool = [*BASE, *LISTS, *RESUBMIT, *PRESETS, *WORDS, *WIDE]
    extras = ["custom", "x", "Enabled", "bark_extra", "_private", "a.b", "", "日本"]
    out = []
    for section, model in st.SECTION_MODELS.items():
        names = list(model.model_fields)
        for _ in range(200):
            keys = rng.sample(names + extras, rng.randint(0, 9))
            raw = {key: rng.choice(pool) for key in keys}
            out.append({"section": section, **run(section, raw)})
        for value in [None, 0, 5, 1.5, "x", True, [], [1], ["a"]]:
            out.append({"section": section, **run(section, value)})
        out.append({"section": section, **run(section, {})})
    for value in [{"a": 1, "b": [1]}, {}, None, "x", []]:
        out.append({"section": "custom", **run("custom", value)})
    return out


def rule_cases() -> dict[str, Any]:
    """The `before` validators, called by themselves."""
    values = [*BASE, *WIDE, *LISTS]
    limits = [
        (1, 600000, 5000),
        (0, 100, 80),
        (10, 7200, 600),
        (0, 10, 3),
        (1, 65535, 8080),
    ]
    floats = [(0, 60, 1.0), (0.5, 2.5, 1.0), (-5, 5, 0.0)]
    return {
        "coerce_bool": [{"in": v, "out": st._coerce_bool(v)} for v in values],
        "coerce_str": [{"in": v, "out": st._coerce_str(v)} for v in values],
        "clamp_int": [
            {
                "limits": list(lim),
                "cases": [{"in": v, "out": st._clamp_int(*lim)(v)} for v in values],
            }
            for lim in limits
        ],
        "clamp_int_allow_zero": [
            {
                "limits": list(lim),
                "cases": [
                    {"in": v, "out": st._clamp_int_allow_zero(*lim)(v)} for v in values
                ],
            }
            for lim in limits
        ],
        # The field is a float, so Pydantic turns the int that `max(0, ...)` can give into one.
        "clamp_float": [
            {
                "limits": [float(x) for x in lim],
                "cases": [
                    {"in": v, "out": float(st._clamp_float(*lim)(v))} for v in values
                ],
            }
            for lim in floats
        ],
    }


def main() -> None:
    defaults = {name: model().model_dump() for name, model in st.SECTION_MODELS.items()}
    data = {
        "defaults": defaults,
        "fields": field_cases(),
        "sections": section_cases(),
        "rules": rule_cases(),
    }
    write_vectors("config_sections", data)


main()
