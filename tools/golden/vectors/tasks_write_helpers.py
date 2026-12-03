"""Record the pure helpers of the write routes, from the Python baseline.

    int         `int(value)` on a value that came out of JSON, as `/api/tasks` and `/api/update`
                call it on the countdown
    sanitize    `_sanitize_selected_options(raw)` of `web_ui_routes/feedback.py`
    from_form   `_selected_options_from_form(raw)` of the same module
    update      `WebFeedbackUI.update_content(prompt, options, task_id)`

A value that came out of JSON is stored as its JSON text, so the replay reads the same number
(`1e3` is not `1000`). An integer result is `{"int": n}` when it fits in 64 bits, and
`{"big": "positive"}` or `{"big": "negative"}` when it does not, because the Rust helper
saturates there. Both callers clamp the result to a few thousand, so the sign is all that
matters. A failed call is `{"error": true}`.

No input holds what the Rust parser refuses (decision D1): an integer of more than 64 bits,
`NaN`, `Infinity` or an exponent that overflows a float. A lone surrogate written as an escape
in a form field is allowed, because `loads_bounded` replaces it with U+FFFD.

`crates/ai-intervention-agent/tests/vectors_tasks_write_helpers.rs` replays the file.
"""

from __future__ import annotations

import json
import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_write_play as play_module
from _tasks_write_gen import RISKY, Gen, document
from _tasks_write_steps import j
from _util import numeric_strings, write_vectors

from ai_intervention_agent.web_ui_routes.feedback import (
    _sanitize_selected_options,
    _selected_options_from_form,
)

INT_MIN = -(2**63)
INT_MAX = 2**63 - 1
DIGITS = {
    "ascii": "0123456789",
    "arabic": "\u0660\u0661\u0662\u0663\u0664\u0665\u0666\u0667\u0668\u0669",
    "fullwidth": "\uff10\uff11\uff12\uff13\uff14\uff15\uff16\uff17\uff18\uff19",
    "devanagari": "\u0966\u0967\u0968\u0969\u096a\u096b\u096c\u096d\u096e\u096f",
}


def int_result(raw: str) -> dict[str, Any]:
    try:
        number = int(json.loads(raw))
    except (TypeError, ValueError, OverflowError):
        return {"error": True}
    if INT_MIN <= number <= INT_MAX:
        return {"int": number}
    return {"big": "positive" if number > 0 else "negative"}


def int_cases() -> list[dict[str, Any]]:
    numbers = [
        "0",
        "-0",
        "1",
        "-1",
        "10",
        "30",
        "240",
        "3600",
        "4294967296",
        "9007199254740993",
        "9223372036854775807",
        "-9223372036854775808",
        "0.0",
        "-0.0",
        "0.5",
        "-0.5",
        "0.999999",
        "1.5",
        "-1.5",
        "10.9",
        "-10.9",
        "1e3",
        "1E3",
        "1e+3",
        "1e-3",
        "2.5e2",
        "123456789.9",
        "9007199254740993.0",
        "9.223372036854775807e18",
        "9.223372036854775808e18",
        "-9.223372036854775808e18",
        "-9.3e18",
        "1e19",
        "1e30",
        "-1e30",
        "1e300",
        "-1e300",
        "1.7976931348623157e308",
        "5e-324",
        "true",
        "false",
        "null",
        "[]",
        "[1]",
        '["30"]',
        "{}",
        '{"a":1}',
    ]
    texts = [
        "30",
        " 30 ",
        "\t30\n",
        "+30",
        "-30",
        "- 30",
        "+-30",
        "--30",
        "30.0",
        "3 0",
        "1_0",
        "1__0",
        "_10",
        "10_",
        "0_0",
        "00",
        "007",
        "-007",
        "0x10",
        "0b1",
        "0o7",
        "1e3",
        "",
        " ",
        "abc",
        "\u0663\u0660",
        "\u0969\u0966",
        "\uff13\uff10",
        "\u00b2",
        "\u2460",
        "\u3000 30 \u3000",
        "30\u00a0",
        "\u00a030",
        "30\x00",
        "\x1c30\x1f",
        "\x85 30",
        "\u200b30",
        "\u20033\u2003",
        "9223372036854775807",
        "9223372036854775808",
        "-9223372036854775808",
        "-9223372036854775809",
        "99999999999999999999999",
        "-99999999999999999999999",
        "1" * 4299,
        "1" * 4300,
        "1" * 4301,
        "0" * 4300 + "1",
        "0" * 4301 + "1",
        "\u0663" * 4300,
        "\u0663" * 4301,
        "1_" * 2000 + "1",
        "1_" * 2150 + "1",
        "-" + "1" * 4300,
        "-" + "1" * 4301,
        " " * 5000 + "1",
        "\u0663" * 2000 + "1" * 2301,
        "\u0663" * 2000 + "1" * 2300,
        "inf",
        "nan",
        "-inf",
        "1e999",
        "0.5",
        "+",
        "-",
        "_",
        "0_",
    ]
    rng = random.Random(21)
    for _ in range(300):
        unit = DIGITS[rng.choice(list(DIGITS))]
        body = "".join(rng.choice(unit) for _ in range(rng.randint(1, 25)))
        sign = rng.choice(["", "", "+", "-"])
        pad = rng.choice(["", "", " ", "\t", "\u3000"])
        texts.append(pad + sign + body + pad)
    for _ in range(40):
        number = rng.randint(INT_MIN, INT_MAX)
        numbers.append(str(number))
        numbers.append(repr(rng.uniform(-1e20, 1e20)))
        numbers.append(repr(float(rng.randint(-(2**62), 2**62))))
    raws = numbers + [j(text) for text in texts]
    raws += [j(text) for text in numeric_strings(rng, 500)]
    return [{"json": raw, "out": int_result(raw)} for raw in raws]


def random_array(gen: Gen) -> list[Any]:
    return [gen.value() for _ in range(gen.between(0, 12))]


def sanitize_cases() -> list[dict[str, Any]]:
    long_options = ["x" * size for size in (10_002, 10_003, 10_004, 10_005)] + [
        "\u4e2d" * 10_003,
        "\u4e2d" * 10_004,
        "\U0001f600" * 10_003,
        "\U0001f600" * 10_004,
    ]
    values: list[Any] = [
        [],
        ["a"],
        ["a", "b", "c"],
        [" a ", "a", "a ", "\ta\n"],
        ["", " ", "\t", "\u3000", "\x1c"],
        [None, "a", None],
        [1, 2.5, -3, True, False, 0.0, -0.0, 2**53],
        [1e-7, 1e16, 1e22, 123456.789, 1.5e300],
        [[1, "a"], [], [[None]], ["it's"], ['say "hi"'], ["both ' and \""]],
        [{"a": 1}, {}, {"b": [True, None, "x"]}, {"it's": "x"}, {"k": 1.0}],
        ["\u4e2d\u6587", "\U0001f600", "e\u0301", "\u00e9", "\u00df"],
        [["\u4e2d", "\U0001f600", "\x01", "\x7f", "\x85", "\u2028", "\u200b", "\xa0"]],
        long_options,
        [" " + option + " " for option in long_options],
        [f"o{n}" for n in range(49)],
        [f"o{n}" for n in range(50)],
        [f"o{n}" for n in range(51)],
        [f"o{n}" for n in range(100)],
        [f"o{n % 60}" for n in range(200)],
        ["", *[f"o{n}" for n in range(60)]],
        ["a"] * 70,
        [str(n) for n in range(60)] + list(range(60)),
        [1, "1", 1.0, True, "True", " 1 ", "1.0"],
        [None, None, None],
        ["a", "A", "\u00e9", "e\u0301", "E\u0301"],
        None,
        "abc",
        "",
        5,
        1.5,
        True,
        False,
        {"a": ["b"]},
        {},
    ]
    gen = Gen(31)
    for _ in range(300):
        values.append(random_array(gen))
    for _ in range(60):
        values.append(gen.value())
    return [
        {"json": j(value), "out": _sanitize_selected_options(value)} for value in values
    ]


def from_form_cases() -> list[dict[str, Any]]:
    raws = [
        "",
        " ",
        "null",
        "[]",
        " [ ] ",
        '["a"]',
        '["a","b","a"]',
        ' [ "a" , " b " ] ',
        '["a",]',
        '[,"a"]',
        '["a" "b"]',
        "[a",
        "a]",
        '{"a":1}',
        '{"selected_options":["a"]}',
        '"a"',
        '"[\\"a\\"]"',
        "5",
        "1.5",
        "true",
        "[true,false,null,1,2.5,-0.0]",
        '[[1],{"k":"v"},[]]',
        '["a\nb"]',
        '["a\tb"]',
        '["a\\nb"]',
        '["a\\u0000b"]',
        '["\\u4e2d\\u6587","\\ud83d\\ude00"]',
        '["a\\ud800b"]',
        '["a\\udc00b"]',
        '["\\ud83d"]',
        '["\\ude00\\ud83d"]',
        '["\\ud83d\\u0041"]',
        '["a\\q"]',
        '["a\\u12"]',
        '\ufeff["a"]',
        '["a"]\u3000',
        '\n["a"]\t',
        '["a"] x',
        '["a"]["b"]',
        '["a"]\x00',
        "\x00",
        "'a'",
        "['a']",
        "[1_0]",
        "[01]",
        "[+1]",
        "[.5]",
        "[1.]",
        "[-]",
        "[--1]",
        "[1e5]",
        "[1E+5]",
        "[1e-5]",
        "[" + "9" * 4301 + "]",
        '["' + "9" * 5000 + '"]',
        "[" + "[" * 5 + "]" * 5 + "]",
        "[" * 50 + "]" * 50,
        "[" * 100 + "]" * 100,
        "[" * 200 + "]" * 200,
        "[" * 400 + "]" * 400,
        "[" * 1000 + "]" * 1000,
        "[" * 5000,
        "[" * 100_000,
        "[[[[[[[[[[1]]]]]]]]]]",
        '["' + "x" * 10_003 + '"]',
        '["' + "x" * 10_004 + '"]',
        "[" + ",".join(f'"o{n}"' for n in range(60)) + "]",
    ]
    gen = Gen(41)
    for _ in range(500):
        text = document(gen, random_array(gen))
        if not RISKY.search(text):
            raws.append(text)
    return [{"raw": raw, "out": _selected_options_from_form(raw)} for raw in raws]


def update_cases() -> list[dict[str, Any]]:
    ui = play_module.new_ui()
    starts: list[dict[str, Any]] = [
        {
            "prompt": "start",
            "options": ["o"],
            "task_id": "t",
            "timeout": 77,
            "feedback": {"user_input": "a", "selected_options": [], "images": []},
            "explicit": True,
            "defaults": [True, False],
        },
        {"prompt": "", "options": [], "task_id": None, "timeout": 240},
    ]
    prompts = [
        "",
        " ",
        "\n",
        "0",
        "x",
        "  padded  ",
        "\u4e2d\u6587 \U0001f600",
        "x" * 5000,
        "\u3000",
    ]
    options: list[Any] = [
        None,
        [],
        ["a"],
        ["a", "a", " "],
        ["\u4e2d", "\U0001f600"],
        ["x" * 600],
    ]
    task_ids: list[Any] = [None, "", "x", " y ", "\u4efb\u52a1", "a" * 600]
    out = []
    for start in starts:
        for prompt in prompts:
            for index, option in enumerate(options):
                task_id = task_ids[(len(out) + index) % len(task_ids)]
                play_module.set_page(ui, start)
                ui._single_task_timeout_explicit = start.get("explicit", False)
                ui.current_options_defaults = list(start.get("defaults", []))
                ui.update_content(prompt, option, task_id)
                out.append(
                    {
                        "start": start,
                        "prompt": prompt,
                        "options": option,
                        "task_id": task_id,
                        "page": play_module.render_page(ui),
                    }
                )
    return out


def main() -> None:
    data: dict[str, Any] = {
        "python": sys.version.split()[0],
        "int": int_cases(),
        "sanitize": sanitize_cases(),
        "from_form": from_form_cases(),
        "update": update_cases(),
    }
    counts = {
        name: len(value) for name, value in data.items() if isinstance(value, list)
    }
    print(counts, file=sys.stderr)
    write_vectors("tasks_write_helpers", data)


if __name__ == "__main__":
    main()
