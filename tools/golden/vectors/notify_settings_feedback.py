"""Record what the feedback routes do: update, reset and the read of the prompts.

The real routes of `WebFeedbackUI` run under the Flask test client (see `_settings.py` for what
is replaced around them). A case holds a `body` (the update only), `headers` (only
`Accept-Language`), `section` (keys written over the stored `feedback` section), `remove` (keys
taken out of it) and `invalid_file` (the config file cannot be parsed). A case with
`route: false` holds a section value that the real manager never returns, such as a text for the
countdown. The pure rules read it. The Rust manager would turn it into its default.

Sets:

- `update`: `POST /api/update-feedback-config`. Records the status and the text of the answer, and
  the keys that the route passed to `update_section` with a value that differs from the section.
- `reset`: `POST /api/reset-feedback-config`. Records the same.
- `prompts`: `GET /api/get-feedback-prompts`. Records the status and the `config` of the answer.
  The `meta` holds the path of the fake config file, so only its `override_env` is kept.

A value that JSON cannot carry (NaN, infinity, an integer beyond 64 bits) is written as a text,
which `int()` and `float()` also accept. Decision D1 leaves the bodies that Rust refuses out on
purpose.
"""

from __future__ import annotations

import json
import random
from typing import Any

import _settings
from _util import numeric_strings, tricky_strings, write_vectors

UPDATE_PATH = "/api/update-feedback-config"
RESET_PATH = "/api/reset-feedback-config"
PROMPTS_PATH = "/api/get-feedback-prompts"

FIELDS = [
    "frontend_countdown",
    "resubmit_prompt",
    "prompt_suffix",
    "resubmit_followups",
    "resubmit_mode",
    "prompt_suffix_presets",
]
IGNORED = [
    "backend_max_wait",
    "skill_dirs",
    "local_image_dirs",
    "auto_resubmit_timeout",
    "frontendCountdown",
    "unknown",
    "",
    " ",
]
LANGUAGES = [
    None,
    "zh-CN",
    "zh-TW",
    "en",
    "fr",
    "zh-CN,en;q=0.5",
    "en;q=0.1, zh-TW;q=0.9",
]
STORED = {
    "frontend_countdown": 100,
    "resubmit_prompt": "old prompt",
    "prompt_suffix": "old suffix",
    "resubmit_followups": ["old a", "old b"],
    "resubmit_mode": "rotate",
    "prompt_suffix_presets": [{"phase": "p", "label": "l", "suffix": "s"}],
    "skill_dirs": ["x"],
    "extra_key": {"a": [1, {"b": None}]},
}
# Past this size a value stays out of the mixed bodies, which would repeat it.
LONG = 1000


def countdown_values(rng: random.Random) -> list[Any]:
    values: list[Any] = [
        -(2**63),
        -100000,
        -1,
        0,
        1,
        5,
        9,
        10,
        11,
        100,
        239,
        240,
        241,
        3599,
        3600,
        3601,
        99999,
        2**31,
        2**63 - 1,
        2**64 - 1,
        -0.0,
        0.0,
        0.5,
        9.99,
        10.0,
        10.5,
        3600.5,
        1e5,
        1e22,
        1e300,
        -1e300,
        5e-324,
        1.7976931348623157e308,
        True,
        False,
        None,
        [],
        [1],
        {},
        {"a": 1},
        "",
        " ",
        "0",
        "-0",
        "9",
        "10",
        "90",
        " 90 ",
        "9_0",
        "9__0",
        "_9",
        "9_",
        "+7",
        "-5",
        "0x5",
        "0b1",
        "1e3",
        "1.5",
        ".5",
        "5.",
        "90.0",
        "\u0661\u0662\u0660",
        "\uff11\uff12\uff10",
        "\u096f\u0966",
        "90\n",
        "\u300090",
        "inf",
        "nan",
        "Infinity",
        "abc",
        "12abc",
        "1,000",
        "9" * 4300,
        "9" * 4301,
        "0" * 4300 + "5",
        "0" * 4301 + "5",
        "1" + "0" * 4299,
        "1" + "0" * 4300,
        "-" + "9" * 4300,
        "-" + "9" * 4301,
        "\u0663" * 4300,
        "\u0663" * 4301,
        "9_" * 4299 + "9",
        "9_" * 4300 + "9",
        "1_" * 2000 + "1",
    ]
    values += numeric_strings(rng, 40)
    return values


def prompt_values(rng: random.Random) -> list[Any]:
    return [
        "",
        " ",
        "\n",
        "\t \n",
        "x",
        "  x  ",
        "x\r\ny",
        "x\ry",
        "x\n\ny",
        "\u3000x\u3000",
        "\u4e2d\u6587",
        "\U0001f600",
        "x" * 99999,
        "x" * 100000,
        "x" * 100001,
        "x" * 100000 + "\U0001f600",
        "\U0001f600" * 100001,
        "a" * 50000 + "\r\n" * 50000,
        *tricky_strings(rng.randint(0, 10**6), 10),
        None,
        True,
        False,
        0,
        1,
        1.5,
        [],
        ["a"],
        {},
        {"a": 1},
    ]


def followup_values(rng: random.Random) -> list[Any]:
    return [
        [],
        ["a"],
        ["a", "b"],
        ["  a  ", "", "  ", "b"],
        ["x"] * 19,
        ["x"] * 20,
        ["x"] * 21,
        ["x"] * 40,
        [str(index) for index in range(25)],
        ["y" * 100000],
        ["y" * 100001],
        ["\u4e2d\u6587", "\U0001f600"],
        ["a\r\nb", "c\rd"],
        tricky_strings(rng.randint(0, 10**6), 5),
        [1],
        ["a", None],
        ["a", True],
        ["a", ["b"]],
        ["a", {"b": 1}],
        [[]],
        [None],
        "text",
        "",
        None,
        {},
        {"a": "b"},
        5,
        1.5,
        True,
        False,
    ]


def mode_values() -> list[Any]:
    return [
        "escalate",
        "rotate",
        "ESCALATE",
        "Rotate",
        " rotate ",
        "\u3000rotate\u3000",
        "ROTATE\n",
        "",
        " ",
        "\t",
        "rotat",
        "rotates",
        "x",
        "none",
        "\u212aelvin",
        "ro\u0074ate",
        "ESCALATE\x00",
        None,
        1,
        0,
        True,
        False,
        1.5,
        [],
        ["rotate"],
        {},
        {"mode": "rotate"},
    ]


def preset_values(rng: random.Random) -> list[Any]:
    entry = {"phase": "p", "label": "l", "suffix": "s"}
    return [
        [],
        [entry],
        [{"phase": " p ", "label": " l ", "suffix": " s "}],
        [{"phase": "", "label": "", "suffix": ""}],
        [{"phase": "", "label": "", "suffix": "only"}],
        [{"phase": "only", "label": "", "suffix": ""}],
        [{"phase": "x" * 40, "label": "y" * 20, "suffix": "z"}],
        [{"phase": "x" * 33, "label": "y" * 17, "suffix": "z" * 100001}],
        [{}],
        [{"extra": 1, "suffix": "a"}],
        [{"phase": "\u4e2d" * 40, "label": "\U0001f600" * 20, "suffix": "a\r\nb"}],
        [entry] * 20,
        [entry] * 21,
        [entry, {"phase": "q"}, {"label": "r"}],
        [{"phase": 1}],
        [{"phase": None, "suffix": "a"}],
        [{"phase": "p", "label": ["l"], "suffix": "s"}],
        [{"phase": "p", "label": "l", "suffix": {"a": 1}}],
        ["str"],
        [1],
        [None],
        [[]],
        [entry, "bad"],
        "x",
        "",
        {},
        {"phase": "p"},
        5,
        True,
        None,
        tricky_strings(rng.randint(0, 10**6), 3),
    ]


def pools(rng: random.Random) -> dict[str, list[Any]]:
    prompts = prompt_values(rng)
    return {
        "frontend_countdown": countdown_values(rng),
        "resubmit_prompt": prompts,
        "prompt_suffix": prompts,
        "resubmit_followups": followup_values(rng),
        "resubmit_mode": mode_values(),
        "prompt_suffix_presets": preset_values(rng),
    }


def is_short(value: Any) -> bool:
    return len(json.dumps(value)) < LONG


def fits(value: Any) -> bool:
    """`int(value)` is not past 63 bits, so the answer can carry it. A value that `int()` refuses
    becomes the default and fits."""
    try:
        return abs(int(value)) < 2**63
    except (TypeError, ValueError, OverflowError):
        return True


def case(
    body: Any = None,
    *,
    headers: dict[str, str] | None = None,
    section: dict[str, Any] | None = None,
    remove: list[str] | None = None,
    invalid_file: bool = False,
    route: bool = True,
) -> dict[str, Any]:
    spec: dict[str, Any] = {}
    if body is not None:
        spec["body"] = body
    if headers:
        spec["headers"] = headers
    if section:
        spec["section"] = section
    if remove:
        spec["remove"] = remove
    if invalid_file:
        spec["invalid_file"] = True
    if not route:
        spec["route"] = False
    return spec


def update_cases(rng: random.Random) -> list[dict[str, Any]]:
    pool = pools(rng)
    cases = []
    for key in FIELDS:
        for index, value in enumerate(pool[key]):
            cases.append(case({key: value}, section=STORED if index % 2 == 0 else None))
    for _ in range(500):
        body: dict[str, Any] = {}
        for key in rng.sample(FIELDS, rng.randint(1, 6)):
            body[key] = rng.choice([v for v in pool[key] if is_short(v)])
        if rng.random() < 0.3:
            body[rng.choice(IGNORED)] = rng.choice([True, 1, "x", None, [], {}])
        cases.append(case(body, section=STORED if rng.random() < 0.5 else None))
    cases += [case({}), case({"unknown": 1})]
    cases += [case({name: value}) for name in IGNORED for value in (True, "x", None)]
    bodies: list[dict[str, Any]] = [
        {},
        {"frontend_countdown": "x"},
        {"resubmit_prompt": 1, "prompt_suffix": []},
        {"resubmit_mode": "x", "resubmit_followups": 5},
        {"frontend_countdown": 30},
        {"prompt_suffix_presets": [1], "frontend_countdown": None},
    ]
    for language in LANGUAGES:
        for body in bodies:
            headers = {"Accept-Language": language} if language else None
            cases.append(case(body, headers=headers))
    for body in (
        {"frontend_countdown": 30},
        {"resubmit_prompt": "p"},
        {"frontend_countdown": "x"},
        {},
    ):
        cases.append(case(body, invalid_file=True, section=STORED))
    return cases


def reset_cases() -> list[dict[str, Any]]:
    custom = {
        "backend_max_wait": 99,
        "frontend_countdown": 77,
        "resubmit_prompt": "mine",
        "resubmit_followups": ["one", "two"],
        "resubmit_mode": "rotate",
        "prompt_suffix": "mine too",
        "prompt_suffix_presets": [{"phase": "p", "label": "l", "suffix": "s"}],
        "skill_dirs": ["a", "b"],
        "local_image_dirs": ["c"],
    }
    return [
        case(),
        case(section=custom),
        case(section={**custom, "extra_key": {"a": [1, {"b": None}]}, "other": 5}),
        case(section=STORED),
        case(section=custom, invalid_file=True),
        case(invalid_file=True),
        case(section=custom, headers={"Accept-Language": "zh-CN"}),
        case(section=custom, headers={"Accept-Language": "en"}),
        case(remove=["skill_dirs", "frontend_countdown"], route=False),
    ]


def prompt_cases(rng: random.Random) -> list[dict[str, Any]]:
    pool = pools(rng)
    cases = [case(), case(section=STORED)]
    countdowns = [value for value in pool["frontend_countdown"] if fits(value)]
    for value in countdowns:
        cases.append(case(section={"frontend_countdown": value}, route=False))
    for value in countdowns[:50]:
        cases.append(
            case(
                section={"auto_resubmit_timeout": value},
                remove=["frontend_countdown"],
                route=False,
            )
        )
    cases += [
        case(remove=["frontend_countdown"], route=False),
        case(remove=["frontend_countdown", "auto_resubmit_timeout"], route=False),
        case(
            section={"frontend_countdown": 55, "auto_resubmit_timeout": 66},
            route=False,
        ),
        case(section={"frontend_countdown": 0}, route=False),
        case(section={"frontend_countdown": 250}, route=False),
    ]
    for key in ("resubmit_prompt", "prompt_suffix"):
        for value in pool[key]:
            cases.append(case(section={key: value}, route=False))
        cases.append(case(remove=[key], route=False))
    for key in ("resubmit_followups", "resubmit_mode", "prompt_suffix_presets"):
        for value in pool[key]:
            cases.append(case(section={key: value}, route=False))
        cases.append(case(remove=[key], route=False))
    cases += [
        case(section={"frontend_countdown": 100}),
        case(section={"resubmit_prompt": "custom prompt", "prompt_suffix": "\ncustom"}),
        case(section={"resubmit_followups": ["a", "b"], "resubmit_mode": "rotate"}),
        case(
            section={
                "prompt_suffix_presets": [{"phase": "p", "label": "l", "suffix": "s"}]
            }
        ),
        case(headers={"Accept-Language": "zh-CN"}),
    ]
    return cases


def sections_for(spec: dict[str, Any]) -> dict[str, dict[str, Any]]:
    stored = _settings.starting_section(_settings.BASE_FEEDBACK, spec.get("section"))
    for key in spec.get("remove", []):
        stored.pop(key, None)
    return {"feedback": stored}


def run_update(spec: dict[str, Any]) -> dict[str, Any]:
    sections = sections_for(spec)
    with _settings.Rig(sections, spec.get("invalid_file", False)) as rig:
        response = _settings.post(UPDATE_PATH, spec["body"], spec.get("headers"))
        saved = rig.config.saved.get("feedback")
        return {
            "status": response.status_code,
            "body": response.get_data(as_text=True),
            "saved": None
            if saved is None
            else _settings.changed(sections["feedback"], saved),
        }


def run_reset(spec: dict[str, Any]) -> dict[str, Any]:
    sections = sections_for(spec)
    with _settings.Rig(sections, spec.get("invalid_file", False)) as rig:
        response = _settings.post(RESET_PATH, {}, spec.get("headers"))
        saved = rig.config.saved.get("feedback")
        return {
            "status": response.status_code,
            "body": response.get_data(as_text=True),
            "saved": None
            if saved is None
            else _settings.changed(sections["feedback"], saved),
        }


def run_prompts(spec: dict[str, Any]) -> dict[str, Any]:
    sections = sections_for(spec)
    with _settings.Rig(sections) as rig:
        response = _settings.get(PROMPTS_PATH, spec.get("headers"))
        answer = response.get_json()
        assert not rig.config.saved
    out: dict[str, Any] = {"status": response.status_code}
    if "config" in answer:
        out["config"] = answer["config"]
        assert answer["meta"]["override_env"] == "AI_INTERVENTION_AGENT_CONFIG_FILE"
        assert answer["meta"]["config_file"] == str(_settings.CONFIG_FILE)
    else:
        out["body"] = response.get_data(as_text=True)
    return out


def record(cases: list[dict[str, Any]], run: Any) -> list[dict[str, Any]]:
    return [{"in": spec, "out": run(spec)} for spec in cases]


def main() -> None:
    rng = random.Random(20261204)
    data: dict[str, Any] = {
        "update": record(update_cases(rng), run_update),
        "reset": record(reset_cases(), run_reset),
        "prompts": record(prompt_cases(rng), run_prompts),
        "base_section": _settings.BASE_FEEDBACK,
    }
    for name in ("update", "reset", "prompts"):
        counts: dict[int, int] = {}
        for item in data[name]:
            counts[item["out"]["status"]] = counts.get(item["out"]["status"], 0) + 1
        print(f"{name}: {len(data[name])} cases, statuses {counts}")
    write_vectors("notify_settings_feedback", data)


if __name__ == "__main__":
    main()
