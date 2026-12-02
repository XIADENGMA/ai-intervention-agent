"""Record vectors for `prompt_switching.py` and `dir_settings.py`.

Covers the setting normalizers, the checks that a REST caller's values can be read, the choice of
a follow-up sentence or a suffix, and the directory-list setting with its `~` expansion.
"""

from __future__ import annotations

import logging
import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import (
    case_mix,
    isolate_config,
    padded,
    tricky_strings,
    write_vectors,
)

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from ai_intervention_agent import dir_settings as ds  # noqa: E402
from ai_intervention_agent import local_images as li  # noqa: E402
from ai_intervention_agent import prompt_switching as ps  # noqa: E402
from ai_intervention_agent import skill_catalog as sc  # noqa: E402

SCALARS: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    2**40,
    0.0,
    1.5,
    "",
    " ",
    "\t\n",
    "a",
    "  a  ",
    "escalate",
    "rotate",
    "ESCALATE",
    " Rotate ",
    "rotat",
    "round-robin",
    "auto",
    "AUTO",
    "~",
    "~/x",
    "/abs",
    "a\x00b",
    "x" * 99,
    "x" * 101,
    "😀" * 101,
    [],
    [""],
    [" "],
    ["a"],
    ["a", " ", "b"],
    ["a", 1, None],
    [["a"]],
    [{"suffix": "s"}],
    {},
    {"a": 1},
    {"suffix": "s"},
    {"phase": "p"},
    {"label": "l"},
    {"phase": 1, "label": 2, "suffix": 3},
    {"phase": "", "label": "", "suffix": ""},
]


def sentence_lists(rng: random.Random, count: int) -> list[Any]:
    words = [
        "a",
        " ",
        "",
        "\t",
        "keep  spacing ",
        "\nlead",
        "x" * 101,
        "😀" * 101,
        3,
        None,
        ["z"],
        "dup",
        "dup",
    ]
    out: list[Any] = []
    for _ in range(count):
        out.append(
            [rng.choice(words) for _ in range(rng.choice([0, 1, 2, 3, 5, 12, 21, 25]))]
        )
    return out


def preset_lists(rng: random.Random, count: int) -> list[Any]:
    pieces: list[Any] = [
        None,
        "",
        " ",
        "first",
        " First ",
        "x" * 40,
        "y" * 17,
        "z" * 33,
        "ß",
        "İ",
        "😀" * 40,
        7,
        ["a"],
    ]
    suffixes: list[Any] = [None, "", " ", "\nS", "s" * 101, "😀", 3, ["a"]]
    out: list[Any] = []
    for _ in range(count):
        items = []
        for _ in range(rng.choice([0, 1, 1, 2, 3, 6, 21, 24])):
            roll = rng.random()
            if roll < 0.1:
                items.append(rng.choice([None, "x", 1, [], ["phase"]]))
                continue
            item: dict[str, Any] = {}
            for key in ("phase", "label"):
                if rng.random() < 0.7:
                    item[key] = rng.choice(pieces)
            if rng.random() < 0.8:
                item["suffix"] = rng.choice(suffixes)
            if rng.random() < 0.15:
                item["other"] = "dropped"
            items.append(item)
        out.append(items)
    return out


def prompt_cases() -> dict[str, Any]:
    rng = random.Random(61)
    modes = [
        *SCALARS,
        *[
            padded(rng, case_mix(rng, word))
            for word in ("escalate", "rotate", "escalate", "rotate")
            for _ in range(20)
        ],
    ]
    followups = [*SCALARS, *sentence_lists(rng, 150)]
    presets = [*SCALARS, *preset_lists(rng, 250)]
    unusable_dicts: list[Any] = [{}, {"other": 1}]
    big = ps.PROMPT_TEXT_MAX_LENGTH
    huge_followups: list[Any] = [
        ["x" * big],
        ["x" * (big + 1)],
        ["😀" * (big + 1)],
        "y" * (big + 1),
    ]
    huge_presets: list[Any] = [
        [{"phase": "p", "suffix": "s" * (big + 1)}],
        {"suffix": "😀" * (big + 1)},
    ]
    for _ in range(300):
        raw: dict[str, Any] = {}
        if rng.random() < 0.6:
            raw["resubmit_followups"] = rng.choice(followups)
        if rng.random() < 0.6:
            raw["resubmit_mode"] = rng.choice(modes)
        if rng.random() < 0.6:
            raw["prompt_suffix_presets"] = rng.choice(presets)
        if rng.random() < 0.2:
            raw["unrelated"] = rng.choice(SCALARS)
        unusable_dicts.append(raw)
    attempts = [-5, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 19, 20, 21, 22, 1000, 2**40]
    picks = []
    for followup in [[], ["a"], ["a", "b"], ["a", "b", "c"], ["a", "b", "c", "d", "e"]]:
        for mode in ("escalate", "rotate", "", "other"):
            for attempt in attempts:
                picks.append(
                    {
                        "in": [attempt, "first", followup, mode],
                        "out": ps.pick_resubmit_prompt(
                            attempt, "first", followup, mode
                        ),
                    }
                )
    texts: list[str | None] = [
        None,
        "",
        " ",
        "first",
        "FIRST",
        " First ",
        "x" * 40,
        "y" * 17,
        "y" * 16,
        "z" * 33,
        "z" * 32,
        "ß",
        "SS",
        "ss",
        "İ",
        "i̇",
        "ǅ",
        "ǆ",
        "Σ",
        "ς",
        "σ",
        "😀" * 40,
        *tricky_strings(62, 40, 6),
    ]
    suffix_picks = []
    normalized = [ps.normalize_suffix_presets(p) for p in presets]
    for plist in [[], *[p for p in normalized if p][:250]]:
        for _ in range(4):
            phase = rng.choice(texts)
            label = rng.choice(texts)
            suffix_picks.append(
                {
                    "in": ["default", plist, phase, label],
                    "out": ps.pick_prompt_suffix("default", plist, phase, label),
                }
            )
    raw_presets: list[Any] = [
        [{"phase": "a", "label": "b", "suffix": "c"}],
        [{"phase": " A ", "suffix": "one"}, {"suffix": "two"}],
        [{"label": "ß", "suffix": "sharp"}],
        [{"phase": "İ", "suffix": "dotted"}],
        [{"phase": "x" * 40, "suffix": "long"}],
        [{"suffix": 5}],
        [{"phase": None, "label": None}],
        [{}],
    ]
    for plist in raw_presets:
        for phase in texts[:20]:
            for label in texts[:20]:
                suffix_picks.append(
                    {
                        "in": ["default", plist, phase, label],
                        "out": ps.pick_prompt_suffix("default", plist, phase, label),
                    }
                )
    return {
        "normalize_resubmit_mode": [
            {"in": x, "out": ps.normalize_resubmit_mode(x)} for x in modes
        ],
        "normalize_resubmit_followups": [
            {"in": x, "out": ps.normalize_resubmit_followups(x)}
            for x in [*followups, *huge_followups]
        ],
        "normalize_suffix_presets": [
            {"in": x, "out": ps.normalize_suffix_presets(x)}
            for x in [*presets, *huge_presets]
        ],
        "unusable_fields": [
            {"in": x, "out": ps.unusable_fields(x)} for x in unusable_dicts
        ],
        "pick_resubmit_prompt": picks,
        "pick_prompt_suffix": suffix_picks,
        "constants": {
            "RESUBMIT_MODE_ESCALATE": ps.RESUBMIT_MODE_ESCALATE,
            "RESUBMIT_MODE_ROTATE": ps.RESUBMIT_MODE_ROTATE,
            "RESUBMIT_MODES": list(ps.RESUBMIT_MODES),
            "RESUBMIT_MODE_DEFAULT": ps.RESUBMIT_MODE_DEFAULT,
            "RESUBMIT_FOLLOWUPS_MAX": ps.RESUBMIT_FOLLOWUPS_MAX,
            "SUFFIX_PRESETS_MAX": ps.SUFFIX_PRESETS_MAX,
            "PROMPT_TEXT_MAX_LENGTH": ps.PROMPT_TEXT_MAX_LENGTH,
            "SUFFIX_PRESET_KEYS": list(ps.SUFFIX_PRESET_KEYS),
        },
    }


def dir_values(rng: random.Random) -> list[Any]:
    entries: list[Any] = [
        "auto",
        "AUTO",
        " auto ",
        "~",
        "~/skills",
        "/abs",
        "rel",
        "  ",
        "",
        "a" * 30,
        "a\x00b",
        "\u3000x\u3000",
        1,
        None,
        True,
        ["x"],
        {"a": 1},
        "dup",
        "dup",
    ]
    out: list[Any] = [*SCALARS]
    for _ in range(300):
        out.append(
            [
                rng.choice(entries)
                for _ in range(rng.choice([0, 1, 2, 3, 8, 31, 32, 33, 40]))
            ]
        )
    limit = ds.MAX_PATH_LENGTH
    out += [
        ["a" * limit],
        ["a" * (limit + 1)],
        ["é" * limit, "b"],
        ["é" * (limit + 1), "b"],
        ["😀" * (limit + 1)],
        " " + "a" * limit + " ",
        " " + "a" * (limit + 1) + " ",
    ]
    out.append([f"d{i}" for i in range(40)])
    out.append([f"d{i}" for i in range(31)] + [" ", "last"])
    out.append([""] * 40 + ["late"])
    return out


def dir_cases() -> dict[str, Any]:
    rng = random.Random(63)
    values = dir_values(rng)
    defaults = [["auto"], [], ["x", "y"]]
    expand_entries = [
        "~",
        "~/",
        "~/x",
        "~/x/",
        "~/x//y/./z",
        "~\\x",
        "~\\",
        "~~",
        "~x_no_such_user_zz",
        "~x_no_such_user_zz/x",
        "/abs/path",
        "/abs//path/./x/",
        "rel/x",
        "./x",
        "../x",
        "a//b",
        "",
        ".",
        "..",
        "~ ",
        " ~/x",
        "\\x",
        "x/~/y",
        "~/.config/..",
        "//double/lead",
        "///triple",
        "é/ü",
        "😀/x",
    ]
    homes: list[str | None] = [
        None,
        "/home/u",
        "/Users/me/",
        "/",
        "rel/home",
        "",
        "/h//x/./y",
    ]
    expands = []
    for home in homes:
        for entry in expand_entries:
            path = ds.expand_user(entry, None if home is None else Path(home))
            expands.append(
                {"in": [entry, home], "out": None if path is None else str(path)}
            )
    return {
        "normalize_dir_list": [
            {"in": [x, d], "out": ds.normalize_dir_list(x, d)}
            for x in values
            for d in defaults
        ],
        "normalize_skill_dirs": [
            {"in": x, "out": sc.normalize_skill_dirs(x)} for x in values
        ],
        "normalize_image_dirs": [
            {"in": x, "out": li.normalize_image_dirs(x)} for x in values
        ],
        "expand_user": expands,
        "constants": {
            "AUTO_TOKEN": ds.AUTO_TOKEN,
            "MAX_CONFIGURED_DIRS": ds.MAX_CONFIGURED_DIRS,
            "MAX_PATH_LENGTH": ds.MAX_PATH_LENGTH,
            "DEFAULT_IMAGE_DIRS": list(li.DEFAULT_IMAGE_DIRS),
            "DEFAULT_SKILL_DIRS": list(sc.DEFAULT_SKILL_DIRS),
        },
    }


def main() -> None:
    write_vectors("config_prompts", {"prompts": prompt_cases(), "dirs": dir_cases()})


main()
