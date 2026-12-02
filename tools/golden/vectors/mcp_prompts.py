"""Record the prompt-switching rules of `prompt_switching.py`.

Covers the three normalizers and the two pickers that the MCP process calls: which sentence
the agent reads after N unanswered questions, and which suffix a task gets.
"""

from __future__ import annotations

import random
from typing import Any

from _util import case_mix, isolate_config, padded, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import prompt_switching as ps  # noqa: E402

LONG = "x" * (ps.PROMPT_TEXT_MAX_LENGTH + 3)

SCALARS: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -3,
    1.5,
    "",
    " ",
    "\u3000",
    "escalate",
    "rotate",
    "ESCALATE",
    " Rotate\n",
    "rotat",
    "rotate!",
    "\u212aotate",
    "Escalat\u0131",
    "a",
]


def mode_cases(rng: random.Random) -> list[Any]:
    cases: list[Any] = list(SCALARS)
    cases += [[], ["rotate"], {}, {"mode": "rotate"}]
    for word in ("escalate", "rotate"):
        for _ in range(40):
            cases.append(padded(rng, case_mix(rng, word)))
    cases += tricky_strings(3, 60)
    return cases


def sentence_pool(rng: random.Random) -> list[Any]:
    pool: list[Any] = [
        "Call the tool",
        " keep leading space",
        "tail space ",
        "",
        "   ",
        "\n\t",
        "\u3000",
        "请再调用一次",
        "emoji 😀",
        7,
        None,
        True,
        1.5,
        ["nested"],
        {"a": "b"},
    ]
    pool += tricky_strings(5, 12, max_len=8)
    return pool


def followup_cases(rng: random.Random) -> list[Any]:
    pool = sentence_pool(rng)
    cases: list[Any] = list(SCALARS)
    cases += [[], [[]], {}, {"a": "b"}, [LONG], ["ok", LONG, "tail"]]
    for _ in range(160):
        size = rng.choice([0, 1, 2, 3, 5, 8])
        cases.append([rng.choice(pool) for _ in range(size)])
    cases.append([f"line {n}" for n in range(30)])
    cases.append([f"line {n}" if n % 2 else " " for n in range(60)])
    cases.append("A single sentence as a plain string")
    cases.append(("tuple",))
    return cases


def preset_value(rng: random.Random) -> Any:
    words = ["plan", "Review", "SHIP", "debug", "测试", "Ünï", "straße", "ΣΊΣΥΦΟΣ", "ǅ"]
    kind = rng.random()
    if kind < 0.08:
        return rng.choice(SCALARS)
    item: dict[str, Any] = {}
    if rng.random() < 0.7:
        item["phase"] = rng.choice(
            [
                padded(rng, case_mix(rng, rng.choice(words))),
                "p" * rng.choice([31, 32, 33, 40]),
                "",
                None,
                5,
            ]
        )
    if rng.random() < 0.7:
        item["label"] = rng.choice(
            [
                padded(rng, case_mix(rng, rng.choice(words))),
                "l" * rng.choice([15, 16, 17, 30]),
                "",
                None,
                False,
            ]
        )
    if rng.random() < 0.85:
        item["suffix"] = rng.choice(
            [
                "\nCall the tool",
                " ",
                "",
                "plain",
                "请调用",
                None,
                12,
                ["x"],
            ]
        )
    if rng.random() < 0.1:
        item["extra"] = "ignored"
    return item


def preset_cases(rng: random.Random) -> list[Any]:
    cases: list[Any] = list(SCALARS)
    cases += [[], [[]], {}, {"suffix": "only suffix"}, {"phase": " Plan "}]
    cases.append([{"suffix": LONG}])
    for _ in range(220):
        size = rng.choice([0, 1, 2, 3, 4, 6])
        cases.append([preset_value(rng) for _ in range(size)])
    cases.append([{"phase": f"p{n}", "suffix": f"s{n}"} for n in range(30)])
    cases.append([preset_value(rng) for _ in range(40)])
    return cases


def main() -> None:
    rng = random.Random(41)
    data: dict[str, Any] = {}

    data["resubmit_mode"] = [
        {"in": value, "out": ps.normalize_resubmit_mode(value)}
        for value in mode_cases(rng)
    ]
    data["resubmit_followups"] = [
        {"in": value, "out": ps.normalize_resubmit_followups(value)}
        for value in followup_cases(rng)
    ]
    preset_inputs = preset_cases(rng)
    data["suffix_presets"] = [
        {"in": value, "out": ps.normalize_suffix_presets(value)}
        for value in preset_inputs
    ]

    picks = []
    for followup_count in range(6):
        followups = [f"follow {n}" for n in range(1, followup_count + 1)]
        for mode in ("escalate", "rotate", "other"):
            for attempt in [-2, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 25, 100]:
                picks.append(
                    {
                        "attempt": attempt,
                        "first": "first sentence",
                        "followups": followups,
                        "mode": mode,
                        "out": ps.pick_resubmit_prompt(
                            attempt, "first sentence", followups, mode
                        ),
                    }
                )
    data["resubmit_prompt"] = picks

    suffixes = []
    normalized = [ps.normalize_suffix_presets(value) for value in preset_inputs]
    normalized = [
        presets
        for presets in normalized
        if presets and all(len(preset["suffix"]) < 1000 for preset in presets)
    ]
    for _ in range(900):
        presets = rng.choice(normalized)
        base = rng.choice(presets)
        phase: Any
        label: Any
        roll = rng.random()
        if roll < 0.55:
            phase = padded(rng, case_mix(rng, base["phase"])) if base["phase"] else None
            label = padded(rng, case_mix(rng, base["label"])) if base["label"] else None
        elif roll < 0.8:
            phase = rng.choice(["plan", "SHIP", "Review", "", None, 3, "x" * 40])
            label = rng.choice(["debug", "测试", "", None, True, "y" * 20])
        else:
            phase = rng.choice(["p" * 40, "p" * 32, "PPPP", None])
            label = rng.choice(["l" * 20, "l" * 16, None, 1.5])
        default = rng.choice(["\nDefault suffix", "", "tail"])
        suffixes.append(
            {
                "default": default,
                "presets": presets,
                "phase": phase,
                "label": label,
                "out": ps.pick_prompt_suffix(default, presets, phase, label),
            }
        )
    suffixes.append(
        {
            "default": "d",
            "presets": [],
            "phase": "plan",
            "label": None,
            "out": ps.pick_prompt_suffix("d", [], "plan", None),
        }
    )
    data["prompt_suffix"] = suffixes
    write_vectors("mcp_prompts", data)


if __name__ == "__main__":
    main()
