"""Record the sample tables of the prompt-switching tests for the server and the page readers.

`tests/test_prompt_switching_page_r1100.py`, `tests/test_prompt_switching_r1099.py` and
`tests/test_prompt_switching_panel_r1101.py` hold tables of values that the three reply settings
(`resubmit_followups`, `resubmit_mode`, `prompt_suffix_presets`) must read the same way in the server
and in the page. This recorder writes those tables once, with what `prompt_switching.py` makes of
them. The Rust server replays `config::prompt_switching` over them, and the Rust page replays
`settings_rules::prompts` over the same file.

Sets:

- `unusable`: `unusable_fields(values)`, the check that a REST body is read without trouble.
- `mode`, `followups`, `presets`: each normalizer over the samples of the tests. An input may be a
  recipe, `{"$repeat": [text, count]}` or `{"$concat": [...]}`, which stands for a long text.
- `sweep`: the scalar values that the readers strip, as ranges. A probe puts the character first
  or last in a phase, or first in a mode.
- `constants`: the limits that both sides share, including the bounds of the reply countdown that
  `tests/test_frontend_input_range_parity.py` ties to the number box of the page.
- `limits`: the lengths that the readers cut at, and what a cut of emoji leaves.
- `picks`: the round sentence and the suffix choice for the tables of the rule tests.
- `section`: `FeedbackSectionConfig.model_validate` over the sections of `TestTheSectionModel`
  and over each sample of the tables, one per section.
- `server`: what `server_config` makes of a `[feedback]` section: the model that
  `get_feedback_config` returns, `pick_resubmit_text`, `_append_prompt_suffix` and the text block
  of `parse_structured_response`. The tests of `TestTheServerSideConfig` give the sections.

Python allows a lone surrogate in a text and JSON files in UTF-8 do not. The sample `"\\ud800"` is
written as U+FFFD. The two are both a character that no rule treats in a special way.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/gap_page_c_prompts.py
"""

from __future__ import annotations

import logging
import sys
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, ranges, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from ai_intervention_agent import prompt_switching as ps  # noqa: E402
from ai_intervention_agent import runtime_constants as rc  # noqa: E402
from ai_intervention_agent import server_config as sc  # noqa: E402
from ai_intervention_agent import task_constants as tc  # noqa: E402
from ai_intervention_agent.shared_types import FeedbackSectionConfig  # noqa: E402

THREE_KEYS = ("resubmit_followups", "resubmit_mode", "prompt_suffix_presets")
LONE_SURROGATE = "\ufffd"


def repeat(character: str, count: int) -> dict[str, Any]:
    return {"$repeat": [character, count]}


def concat(*parts: Any) -> dict[str, Any]:
    return {"$concat": list(parts)}


def resolve(value: Any) -> Any:
    """The text that a recipe stands for."""
    if isinstance(value, list):
        return [resolve(item) for item in value]
    if isinstance(value, dict):
        if "$repeat" in value:
            character, count = value["$repeat"]
            return character * count
        if "$concat" in value:
            return "".join(resolve(part) for part in value["$concat"])
        return {key: resolve(item) for key, item in value.items()}
    return value


# What the three readers take: (name, value). From TestUnusableFields of r1100.
READABLE: list[tuple[str, Any]] = [
    ("resubmit_followups", []),
    ("resubmit_followups", ["a"]),
    ("resubmit_followups", ["a", "b", "c"]),
    ("resubmit_followups", [""]),
    ("resubmit_followups", ["   ", "\n"]),
    ("resubmit_followups", ["x"] * 30),
    ("resubmit_mode", "escalate"),
    ("resubmit_mode", "rotate"),
    ("resubmit_mode", " ROTATE "),
    ("resubmit_mode", "Escalate\n"),
    ("resubmit_mode", ""),
    ("resubmit_mode", "   "),
    ("prompt_suffix_presets", []),
    ("prompt_suffix_presets", [{}]),
    ("prompt_suffix_presets", [{"phase": "review"}]),
    ("prompt_suffix_presets", [{"phase": None, "label": None, "suffix": None}]),
    ("prompt_suffix_presets", [{"phase": "a", "label": "b", "suffix": "c"}]),
    ("prompt_suffix_presets", [{"phase": "a", "something_else": 5}]),
    ("prompt_suffix_presets", [{"suffix": "x"}] * 30),
]

# What they refuse: (name, value).
UNREADABLE: list[tuple[str, Any]] = [
    ("resubmit_followups", "a sentence"),
    ("resubmit_followups", 5),
    ("resubmit_followups", True),
    ("resubmit_followups", False),
    ("resubmit_followups", 1.5),
    ("resubmit_followups", {"a": "b"}),
    ("resubmit_followups", [1]),
    ("resubmit_followups", ["a", 1]),
    ("resubmit_followups", ["a", None]),
    ("resubmit_followups", [["a"]]),
    ("resubmit_followups", [{"a": "b"}]),
    ("resubmit_followups", [True]),
    ("resubmit_mode", 5),
    ("resubmit_mode", True),
    ("resubmit_mode", False),
    ("resubmit_mode", []),
    ("resubmit_mode", ["rotate"]),
    ("resubmit_mode", {"mode": "rotate"}),
    ("resubmit_mode", "rotat"),
    ("resubmit_mode", "rotate!"),
    ("resubmit_mode", "escalate rotate"),
    ("resubmit_mode", "\ufeffrotate"),
    ("prompt_suffix_presets", "a"),
    ("prompt_suffix_presets", 5),
    ("prompt_suffix_presets", True),
    ("prompt_suffix_presets", {"phase": "a"}),
    ("prompt_suffix_presets", [1]),
    ("prompt_suffix_presets", ["a"]),
    ("prompt_suffix_presets", [None]),
    ("prompt_suffix_presets", [[{"phase": "a"}]]),
    ("prompt_suffix_presets", [{"phase": 5}]),
    ("prompt_suffix_presets", [{"label": True}]),
    ("prompt_suffix_presets", [{"suffix": ["x"]}]),
    ("prompt_suffix_presets", [{"suffix": {"a": "b"}}]),
    ("prompt_suffix_presets", [{"phase": "a"}, 5]),
]

# Whole bodies: what the route passes to `unusable_fields`.
BODIES: list[dict[str, Any]] = [
    {},
    {"resubmit_prompt": 5, "other": [1]},
    {"resubmit_followups": None},
    {"resubmit_mode": None},
    {"prompt_suffix_presets": None},
    {"prompt_suffix_presets": [1], "resubmit_mode": "x", "resubmit_followups": "a"},
    {"resubmit_followups": ["a"], "resubmit_mode": 5},
    {
        "frontend_countdown": "soon",
        "resubmit_prompt": 5,
        "resubmit_followups": "a",
        "resubmit_mode": "x",
        "prompt_suffix_presets": [1],
    },
    {
        "resubmit_followups": ["a"],
        "resubmit_mode": "rotate",
        "prompt_suffix_presets": [],
    },
]

# The samples that both readers meet in `TestTheReadersAgreeWithPython` of r1100, and the tables of
# the rule tests of r1099 (what a file or a body can hold).
FOLLOWUP_SAMPLES: list[Any] = [
    [],
    ["a"],
    ["a", "b", "c"],
    ["  a  ", "\nb\n"],
    ["", " ", "\t", "\u00a0", "\u3000", "\u2028", "\x1c", "\x85"],
    ["\u200b"],
    ["\ufeff"],
    ["a", 1, None, True, ["x"], {"k": "v"}, "b"],
    "single",
    "  ",
    "",
    None,
    5,
    True,
    {"a": "b"},
    ["a"] * 25,
    [" "] * 5 + ["x"] * 25,
    [repeat("x", 100_001)],
    [repeat("😀", 100_001)],
    [concat(repeat("😀", 50_000), repeat("x", 50_001))],
    [repeat("x", 100_000)],
    [LONE_SURROGATE],
    ["a\u2028b", "\u0085c"],
    # r1099
    ["a", "", "  ", "\n", "b"],
    ["a", None, 3, ["x"], {"k": "v"}, "b"],
    ["", "  "] * 30 + [f"s{n}" for n in range(25)],
    [f"s{n}" for n in range(50)],
    [repeat("x", 100_005), "y"],
    "one",
    "   ",
    1.5,
]

PRESET_SAMPLES: list[Any] = [
    [],
    [{}],
    [{"phase": ""}],
    [{"phase": "review"}],
    [{"phase": " Review ", "label": " Auth ", "suffix": "\nS "}],
    [{"suffix": "x"}],
    [{"suffix": "  "}],
    [{"phase": "   ", "label": "\u3000"}],
    [{"phase": 5, "label": None, "suffix": ["x"]}],
    [{"phase": "a", "extra": 1}],
    {"phase": "a"},
    {"suffix": "x"},
    "x",
    None,
    5,
    True,
    [1, "a", None, {"phase": "a"}],
    [{"phase": "a"}] * 25,
    [{}] * 5 + [{"phase": "a"}] * 25,
    [{"phase": "p" * 40, "label": "l" * 40}],
    [{"phase": "😀" * 40, "label": "😀" * 20}],
    [{"suffix": repeat("x", 100_001)}],
    [{"suffix": repeat("😀", 100_001)}],
    [{"phase": "\u00a0 a \u3000"}],
    [{"phase": "\ufeffa"}],
    [{"phase": LONE_SURROGATE}],
    # r1099
    [
        {"phase": "review", "label": "", "suffix": "\nA"},
        {"phase": "", "label": "Auth", "suffix": ""},
        {"phase": "x", "label": "y", "suffix": "z"},
    ],
    1.5,
    [{"phase": "a", "suffix": "S"}],
    {"phase": "plan", "suffix": "S"},
    ["review", 3, None, ["phase", "x"], {"phase": "keep", "suffix": "S"}],
    [{"phase": "  ", "label": "\n", "suffix": ""}],
    [{"phase": None, "label": None, "suffix": None}],
    [{"phase": 3, "label": 4, "suffix": 5}],
    [{"unrelated": "x"}],
    [{"phase": "  review\n", "label": " Auth ", "suffix": "\n  keep me \n"}],
    [{"phase": "x", "suffix": 7}],
    [{"phase": "p" * 100, "label": "l" * 100, "suffix": "S"}],
    [{"suffix": "s" * 100_009}],
    [{"phase": f"p{n}", "suffix": "S"} for n in range(50)],
    [{}] * 40 + [{"phase": f"p{n}"} for n in range(25)],
    [{"phase": "x", "extra": "y", "label": None}],
    [{"phase": " a ", "suffix": "S", "extra": 1}],
]

MODE_SAMPLES: list[Any] = [
    "escalate",
    "rotate",
    " ROTATE ",
    "Rotate\n",
    "\u00a0rotate\u00a0",
    "\ufeffrotate",
    "",
    "  ",
    None,
    5,
    True,
    [],
    {},
    "rotat",
    "rotate!",
    "ｒｏｔａｔｅ",
    "ESCALATE",
    "eſcalate",
    # r1099 and r1101
    "Rotate",
    "  ROTATE\n",
    "escalate ",
    "shuffle",
    "rotate,escalate",
    1,
    ["rotate"],
    {"mode": "rotate"},
    "\u3000escalate\u3000",
    "\x1crotate",
    "rotate\x85",
]


def sweep_values() -> dict[str, list[list[int]]]:
    """The code points that each reader strips, over all the scalar values."""
    blank: list[int] = []
    phase_first: list[int] = []
    phase_last: list[int] = []
    mode_first: list[int] = []
    for code in range(0x110000):
        if 0xD800 <= code < 0xE000:
            continue
        char = chr(code)
        if not ps.normalize_resubmit_followups([char]):
            blank.append(code)
        kept = ps.normalize_suffix_presets([{"phase": char + "x"}])
        if kept and len(kept[0]["phase"]) == 1:
            phase_first.append(code)
        kept = ps.normalize_suffix_presets([{"phase": "x" + char}])
        if kept and len(kept[0]["phase"]) == 1:
            phase_last.append(code)
        if ps.normalize_resubmit_mode(char + "rotate") == "rotate":
            mode_first.append(code)
    return {
        "followups_blank": ranges(blank),
        "phase_first": ranges(phase_first),
        "phase_last": ranges(phase_last),
        "mode_first": ranges(mode_first),
    }


def cut_lengths() -> dict[str, int]:
    """What a cut of emoji leaves, counted in code points."""
    sentence = "😀" * (ps.PROMPT_TEXT_MAX_LENGTH + 3)
    phase = "😀" * (tc.LOOP_LABEL_MAX_LENGTH + 3)
    label = "😀" * (tc.HEADER_LABEL_MAX_LENGTH + 3)
    followups = ps.normalize_resubmit_followups([sentence])
    presets = ps.normalize_suffix_presets(
        [{"phase": phase, "label": label, "suffix": sentence}]
    )
    return {
        "sentence": len(followups[0]),
        "phase": len(presets[0]["phase"]),
        "label": len(presets[0]["label"]),
        "suffix": len(presets[0]["suffix"]),
    }


def picks() -> dict[str, list[dict[str, Any]]]:
    """The tables of `TestPickResubmitPrompt` and `TestPickPromptSuffix` of r1099."""
    first = "FIRST"
    rounds = [
        (1, [], "escalate"),
        (2, [], "escalate"),
        (50, [], "rotate"),
        (1, ["F2", "F3"], "escalate"),
        (2, ["F2", "F3"], "escalate"),
        (3, ["F2", "F3"], "escalate"),
        (4, ["F2", "F3"], "escalate"),
        (1000, ["F2", "F3"], "escalate"),
        (2, ["only"], "escalate"),
        (9, ["only"], "escalate"),
        (1, ["F2", "F3"], "rotate"),
        (2, ["F2", "F3"], "rotate"),
        (3, ["F2", "F3"], "rotate"),
        (4, ["F2", "F3"], "rotate"),
        (5, ["F2", "F3"], "rotate"),
        (7, ["F2", "F3"], "rotate"),
        (2, ["only"], "rotate"),
        (3, ["only"], "rotate"),
        (4, ["only"], "rotate"),
        (0, ["F2"], "escalate"),
        (-3, ["F2"], "rotate"),
        (9, ["F2", "F3"], "nonsense"),
    ]
    for mode in ("escalate", "rotate"):
        for count in range(5):
            followups = [f"F{n}" for n in range(2, 2 + count)]
            rounds.extend((attempt, followups, mode) for attempt in range(1, 80))
    resubmit = [
        {
            "in": [attempt, first, followups, mode],
            "out": ps.pick_resubmit_prompt(attempt, first, followups, mode),
        }
        for attempt, followups, mode in rounds
    ]

    default = "\nDEFAULT"
    table = [
        {"phase": "review", "label": "", "suffix": "\nREVIEW"},
        {"phase": "", "label": "Auth", "suffix": ""},
        {"phase": "plan", "label": "Auth", "suffix": "\nPLAN-AUTH"},
        {"phase": "", "label": "", "suffix": "\nCATCH-ALL"},
    ]
    both = [{"phase": "plan", "label": "Auth", "suffix": "\nBOTH"}]
    conditioned = [{"phase": "review", "label": "", "suffix": "S"}]
    loop = tc.LOOP_LABEL_MAX_LENGTH
    head = tc.HEADER_LABEL_MAX_LENGTH
    cases: list[tuple[list[dict[str, Any]], Any, Any]] = [
        ([], "review", "Auth"),
        ([], None, None),
        (table, "review", None),
        (table, None, "Auth"),
        (table, "review", "Auth"),
        (table, "plan", "Auth"),
        (both, "plan", "Auth"),
        (both, "plan", "Other"),
        (both, "other", "Auth"),
        (both, "plan", None),
        (both, None, "Auth"),
        (table, "anything", "else"),
        (table, None, None),
        (table[:3], "deploy", "Billing"),
        (table[:3], None, None),
        (conditioned, None, None),
        (conditioned, "", ""),
        (conditioned, "   ", "\n"),
        *(
            (table, phase, None)
            for phase in ("review", "REVIEW", "Review", "  review  ", "\nreview\t")
        ),
        ([{"phase": "  RevIew ", "label": "", "suffix": "S"}], "review", None),
        ([{"phase": "code review", "label": "", "suffix": "S"}], "code review", None),
        ([{"phase": "code review", "label": "", "suffix": "S"}], "codereview", None),
        ([{"phase": "code review", "label": "", "suffix": "S"}], "code  review", None),
        (
            [{"phase": "p" * loop, "label": "", "suffix": "S"}],
            "p" * loop + "tail",
            None,
        ),
        (
            [{"phase": "", "label": "l" * head, "suffix": "S"}],
            None,
            "l" * head + "tail",
        ),
        ([{"phase": "p" * 80, "label": "", "suffix": "S"}], "p" * 80, None),
        ([{"phase": "p" * 80, "label": "", "suffix": "S"}], "p" * loop, None),
        ([{"phase": "", "label": "l" * 80, "suffix": "S"}], None, "l" * 80),
        ([{"phase": "", "label": "l" * 80, "suffix": "S"}], None, "l" * head),
        ([{"phase": "", "label": "l" * 80, "suffix": "S"}], None, "l" * (head - 1)),
        ([{"phase": "😀" * loop, "label": "", "suffix": "S"}], "😀" * (loop + 4), None),
        ([{"phase": "STRASSE", "label": "", "suffix": "S"}], "Stra\u00dfe", None),
        ([{"phase": "x", "label": ""}], "x", None),
        ([{"phase": "x", "label": "", "suffix": None}], "x", None),
    ]
    suffix = [
        {
            "in": [default, entries, phase, label],
            "out": ps.pick_prompt_suffix(default, entries, phase, label),
        }
        for entries, phase, label in cases
    ]
    return {"resubmit": resubmit, "suffix": suffix}


class _Manager:
    """The config manager that the settings tests of r1099 put in place of the real one."""

    def __init__(self, section: dict[str, Any]) -> None:
        self.section = section

    def get_section(self, name: str) -> dict[str, Any]:
        assert name == "feedback"
        return self.section


# The base of a `[feedback]` section for the server-side cases: valid waits and prompts, so that
# the three settings are the only keys that vary.
BASE_SECTION: dict[str, Any] = {
    "backend_max_wait": 600,
    "frontend_countdown": 240,
    "resubmit_prompt": "FIRST",
    "prompt_suffix": "\nS",
}


def section_cases() -> dict[str, Any]:
    """`FeedbackSectionConfig.model_validate` over the sections of `TestTheSectionModel`.

    The three sections of the test come first, and their whole dump is kept. The samples of the
    tables follow, one per section, with the three keys of the dump only.
    """
    literals: list[dict[str, Any]] = [
        {},
        {
            "resubmit_followups": ["a", "", "b"],
            "resubmit_mode": " ROTATE ",
            "prompt_suffix_presets": [{"phase": " x "}, {}, "junk"],
        },
        {
            "frontend_countdown": 123,
            "resubmit_followups": 7,
            "resubmit_mode": ["no"],
            "prompt_suffix_presets": "text",
        },
    ]
    literal_cases = [
        {"in": raw, "out": FeedbackSectionConfig.model_validate(raw).model_dump()}
        for raw in literals
    ]
    # `FeedbackSectionConfig()` is the empty section: what the test calls "the defaults".
    assert FeedbackSectionConfig().model_dump() == literal_cases[0]["out"]

    sweep = []
    for key, samples in (
        ("resubmit_followups", FOLLOWUP_SAMPLES),
        ("resubmit_mode", MODE_SAMPLES),
        ("prompt_suffix_presets", PRESET_SAMPLES),
    ):
        for sample in samples:
            raw = {key: resolve(sample)}
            dump = FeedbackSectionConfig.model_validate(raw).model_dump()
            sweep.append({"in": raw, "out": {name: dump[name] for name in THREE_KEYS}})
    return {"literals": literal_cases, "sweep": sweep}


def feedback_config_of(section: dict[str, Any]) -> sc.FeedbackConfig:
    """`get_feedback_config()` with `get_config` giving `section`, as the tests do."""
    with mock.patch.object(sc, "get_config", lambda: _Manager(section)):
        return sc.get_feedback_config()


def server_cases() -> dict[str, Any]:
    """`TestTheServerSideConfig`: the model, the reader, the round sentence and the suffix."""
    sections: list[dict[str, Any]] = [
        # test_feedback_config_reads_the_three_settings, as the section a user would write
        {
            "backend_max_wait": 600,
            "frontend_countdown": 240,
            "resubmit_prompt": "P",
            "prompt_suffix": "S",
            "resubmit_followups": ["a", " ", "b"],
            "resubmit_mode": "Rotate",
            "prompt_suffix_presets": [{"label": " Auth ", "suffix": "x"}, 4],
        },
        # test_feedback_config_defaults_are_the_old_behaviour
        {
            "backend_max_wait": 600,
            "frontend_countdown": 240,
            "resubmit_prompt": "P",
            "prompt_suffix": "S",
        },
        # test_get_feedback_config_reads_them_from_the_section
        {
            "backend_max_wait": 600,
            "frontend_countdown": 240,
            "resubmit_prompt": "FIRST",
            "prompt_suffix": "\nS",
            "resubmit_followups": ["F2", "", "F3"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": [{"phase": "review", "suffix": "R"}],
        },
        # test_get_feedback_config_with_a_section_from_before_this_round
        {"resubmit_prompt": "FIRST", "prompt_suffix": "\nS"},
        # test_get_feedback_config_with_unusable_values
        {
            "resubmit_followups": {"not": "a list"},
            "resubmit_mode": 12,
            "prompt_suffix_presets": [None, "x", 3],
        },
    ]
    for key, samples in (
        ("resubmit_followups", FOLLOWUP_SAMPLES),
        ("resubmit_mode", MODE_SAMPLES),
        ("prompt_suffix_presets", PRESET_SAMPLES),
    ):
        sections.extend({**BASE_SECTION, key: resolve(sample)} for sample in samples)
    config_cases = [
        {"in": section, "out": feedback_config_of(section).model_dump()}
        for section in sections
    ]

    # test_pick_resubmit_text_follows_the_configuration, and the same over more settings.
    text_sections: list[dict[str, Any]] = [
        {"resubmit_followups": ["F2"], "resubmit_mode": "rotate"},
        {"resubmit_followups": ["F2"], "resubmit_mode": "escalate"},
        {"resubmit_followups": [], "resubmit_mode": "rotate"},
        {"resubmit_followups": ["F2", "F3", "F4"], "resubmit_mode": "rotate"},
        {"resubmit_followups": ["F2", "F3", "F4"], "resubmit_mode": "escalate"},
        {"resubmit_followups": ["F2", "", "F3"], "resubmit_mode": " ROTATE "},
        {},
    ]
    text_cases = []
    for extra in text_sections:
        section = {**BASE_SECTION, **extra}
        config = feedback_config_of(section)
        with mock.patch.object(sc, "get_feedback_config", return_value=config):
            for attempt in (*range(1, 9), 20, 21):
                text_cases.append(
                    {
                        "in": [section, "FIRST", attempt],
                        "out": sc.pick_resubmit_text("FIRST", attempt),
                    }
                )

    # test_append_prompt_suffix_follows_the_task, and the same over more tables.
    review_table = [
        {"phase": "review", "label": "", "suffix": "\nREVIEW"},
        {"phase": "", "label": "Auth", "suffix": ""},
    ]
    suffix_sections: list[dict[str, Any]] = [
        {"prompt_suffix": "\nDEFAULT", "prompt_suffix_presets": review_table},
        {"prompt_suffix": "", "prompt_suffix_presets": review_table},
        {"prompt_suffix": "\nDEFAULT", "prompt_suffix_presets": []},
        {
            "prompt_suffix": "\nDEFAULT",
            "prompt_suffix_presets": [
                {"phase": "plan", "label": "Auth", "suffix": "\nPLAN-AUTH"}
            ],
        },
    ]
    calls: list[tuple[str, str | None, str | None]] = [
        ("t", None, None),
        ("t", "review", None),
        ("t", None, "Auth"),
        ("t", "other", "Other"),
        ("t", "plan", "Auth"),
        ("t", "plan", "Other"),
        ("t\nREVIEW", "review", None),
        ("t\nDEFAULT", None, None),
        ("t\nPLAN-AUTH", "plan", "Auth"),
        ("", None, None),
        ("", "review", None),
    ]
    suffix_cases = []
    parse_cases = []
    for extra in suffix_sections:
        section = {**BASE_SECTION, **extra}
        config = feedback_config_of(section)
        with mock.patch.object(sc, "get_feedback_config", return_value=config):
            for text, phase, label in calls:
                suffix_cases.append(
                    {
                        "in": [section, text, phase, label],
                        "out": sc._append_prompt_suffix(
                            text, loop_phase=phase, header_label=label
                        ),
                    }
                )
            # test_parse_structured_response_passes_the_task_values_on: the last block is
            # the text, and the suffix of the task is the end of it.
            for phase, label in [(None, None), ("plan", "Auth"), ("review", None)]:
                blocks = sc.parse_structured_response(
                    {"user_input": "hi"}, loop_phase=phase, header_label=label
                )
                parse_cases.append(
                    {
                        "in": [section, {"user_input": "hi"}, phase, label],
                        "out": blocks[-1].text,  # ty: ignore[missing-union-attribute]
                    }
                )
    return {
        "config": config_cases,
        "text": text_cases,
        "suffix": suffix_cases,
        "parse": parse_cases,
    }


def main() -> None:
    names = {
        "resubmit_followups": ps.normalize_resubmit_followups,
        "resubmit_mode": ps.normalize_resubmit_mode,
        "prompt_suffix_presets": ps.normalize_suffix_presets,
    }
    unusable = [
        {
            "in": {name: resolve(value)},
            "out": ps.unusable_fields({name: resolve(value)}),
        }
        for name, value in [*READABLE, *UNREADABLE]
    ]
    unusable += [
        {"in": {name: None}, "out": ps.unusable_fields({name: None})}
        for name in THREE_KEYS
    ]
    unusable += [{"in": body, "out": ps.unusable_fields(body)} for body in BODIES]

    # What passes the check is read without trouble: reading what was read changes nothing.
    settled = []
    for name, value in READABLE:
        once = names[name](value)
        settled.append(
            {"name": name, "in": value, "once": once, "twice": names[name](once)}
        )

    data = {
        "about": __doc__.split("\n\n")[0],
        "constants": {
            "modes": list(ps.RESUBMIT_MODES),
            "mode_default": ps.RESUBMIT_MODE_DEFAULT,
            "followups_max": ps.RESUBMIT_FOLLOWUPS_MAX,
            "presets_max": ps.SUFFIX_PRESETS_MAX,
            "text_max": ps.PROMPT_TEXT_MAX_LENGTH,
            "phase_max": tc.LOOP_LABEL_MAX_LENGTH,
            "label_max": tc.HEADER_LABEL_MAX_LENGTH,
            "countdown_min": rc.AUTO_RESUBMIT_TIMEOUT_MIN,
            "countdown_max": rc.AUTO_RESUBMIT_TIMEOUT_MAX,
            "countdown_default": rc.AUTO_RESUBMIT_TIMEOUT_DEFAULT,
        },
        "unusable": unusable,
        "settled": settled,
        "mode": [{"in": s, "out": ps.normalize_resubmit_mode(s)} for s in MODE_SAMPLES],
        "followups": [
            {"in": s, "out": ps.normalize_resubmit_followups(resolve(s))}
            for s in FOLLOWUP_SAMPLES
        ],
        "presets": [
            {"in": s, "out": ps.normalize_suffix_presets(resolve(s))}
            for s in PRESET_SAMPLES
        ],
        "sweep": sweep_values(),
        "limits": cut_lengths(),
        "picks": picks(),
        "section": section_cases(),
        "server": server_cases(),
    }
    write_vectors("gap_page_c_prompts", data)


if __name__ == "__main__":
    main()
