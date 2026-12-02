"""Record the argument errors of the `interactive_feedback` tool.

FastMCP checks the arguments of a tool call with a pydantic `TypeAdapter` built from the
function signature. A bad call fails with pydantic's error text, which the client reads. This
recorder builds the same adapter, feeds it many argument sets and records `str(error)`, or
`"OK"` when the arguments pass. The Rust port builds the text itself and must match.
"""

from __future__ import annotations

import random
import warnings
from typing import Any

from _util import isolate_config, write_vectors

isolate_config()
warnings.simplefilter("ignore")

import pydantic  # noqa: E402
from fastmcp.server.dependencies import without_injected_parameters  # noqa: E402
from fastmcp.tools.function_tool import _wrap_body_errors  # noqa: E402
from fastmcp.utilities.types import get_cached_typeadapter  # noqa: E402

import ai_intervention_agent.server_feedback as sf  # noqa: E402

STRING_PARAMS = [
    "message",
    "summary",
    "prompt",
    "project_directory",
    "submit_button_text",
    "feedback_placeholder",
    "header_label",
    "loop_id",
    "loop_objective",
    "loop_phase",
    "success_criteria",
    "iteration_label",
    "feedback_type",
    "priority",
    "language",
    "user_id",
    "task_id",
]
LIST_PARAMS = ["predefined_options", "options", "tags"]
INT_PARAMS = ["timeout", "timeout_seconds"]
UNKNOWN = [
    "predefined_options_defaults",
    "zzz",
    "ctx",
    "Message",
    "",
    "message ",
    "名字",
    "a b",
]


def build_adapter() -> Any:
    body_fn = _wrap_body_errors(sf.interactive_feedback, materialize_generators=True)
    wrapper_fn = without_injected_parameters(body_fn, run_in_thread=False)
    exec_fn = _wrap_body_errors(wrapper_fn)
    return get_cached_typeadapter(exec_fn)


ADAPTER = build_adapter()


def run(arguments: dict[str, Any]) -> str:
    try:
        result = ADAPTER.validate_python(arguments)
    except pydantic.ValidationError as error:
        return str(error)
    if hasattr(result, "close"):
        result.close()
    return "OK"


LONG_ASCII = ["q" * n for n in (1, 30, 47, 48, 49, 50, 51, 52, 80, 200)]
WIDE = [
    "中" * 30,
    "中" * 49,
    "中" * 60,
    "😀" * 49,
    "😀" * 70,
    "é" * 60,
    "e\u0301" * 30,
    "\u200d" * 55,
    "a\nb" * 20,
    "it's " * 12,
    "\x00" * 52,
]
NUMBER_TEXT = [
    "5",
    " 7 ",
    "\t8\n",
    "7.0",
    "7.00",
    "7.",
    ".0",
    "7.5",
    "1e3",
    "1E3",
    "+5",
    "-5",
    "--5",
    "+",
    "-",
    "",
    " ",
    "0x10",
    "1_000",
    "١٢٣",
    "１２３",
    "00012",
    "-0",
    "9223372036854775807",
    "9223372036854775808",
    "-9223372036854775809",
    "12345678901234567890123",
    "1" * 4300,
    "1" * 4301,
    "nan",
    "inf",
    "five",
    "5 5",
    "5\u00a0",
    "\u20035\u2003",
    "5\x1f",
    "5.0e0",
    "5.1",
    "0.0",
    "-0.0",
    "1.0000000000000000000000000000001",
    "1__0",
    "_1",
    "1_",
    "1_0.0",
    "1.0_0",
    "1_.0",
    "-1_0",
    "+_1",
    "0_0",
    "1_000.0",
    "é" * 2200,
    "é" * 2100,
    "1 " * 2200,
    "9" * 4300 + " ",
    "\n" + "9" * 4300,
    "1.0" + "0" * 4300,
    "-" + "1" * 4300,
    "-" + "1" * 4301,
    "+" + "1" * 4300,
    "+" + "1" * 4301,
    "9" * 2150 + "_" + "9" * 2150,
    "9" * 2150 + "_" + "9" * 2151,
    "9" * 4301 + "x",
    "9" * 4300 + "x",
    "9" * 4301 + ".0",
    "9" * 4300 + ".0",
    "x" + "9" * 4301,
]
INTS = [0, 1, -1, 30, 600, 2**31, 2**62, 2**63 - 1, -(2**63)]
FLOATS = [
    0.0,
    -0.0,
    1.0,
    5.5,
    -2.5,
    1e18,
    9.3e18,
    1e19,
    1e30,
    -1e30,
    1e300,
    0.1,
    123456789.0,
    4.0e15,
]
CONTAINERS = [
    [],
    [1],
    ["a", "b"],
    [[1], {"a": 2}],
    {},
    {"a": 1},
    {"label": "x", "default": True},
    {"a": "b" * 80},
    [None, True],
    list(range(40)),
    {f"key{n}": n for n in range(12)},
]


def pick_invalid_for_string(rng: random.Random) -> Any:
    return rng.choice(
        [
            0,
            5,
            -3,
            1.5,
            True,
            False,
            [],
            ["a"],
            {},
            {"a": 1},
            *INTS[:4],
            *FLOATS[:4],
            *CONTAINERS,
        ]
    )


def pick_invalid_for_list(rng: random.Random) -> Any:
    return rng.choice(
        [
            "abc",
            "",
            5,
            1.5,
            True,
            False,
            {},
            {"a": 1},
            {"label": "x"},
            *LONG_ASCII,
            *WIDE,
        ]
    )


def pick_invalid_for_int(rng: random.Random) -> Any:
    return rng.choice(
        [
            *NUMBER_TEXT,
            *FLOATS,
            *INTS,
            True,
            False,
            *CONTAINERS,
            *LONG_ASCII,
            *WIDE,
        ]
    )


def valid_string(rng: random.Random) -> Any:
    return rng.choice(["hello", "", " ", "中文", None, None, "x" * 40])


def valid_list(rng: random.Random) -> Any:
    return rng.choice(
        [
            [],
            ["a", "b"],
            [{"label": "x", "default": True}],
            [["x", True]],
            None,
            None,
            [1, None, {}],
        ]
    )


def valid_int(rng: random.Random) -> Any:
    return rng.choice([None, 0, 5, 600, -1, 5.0, "5", True])


def random_arguments(rng: random.Random) -> dict[str, Any]:
    names = STRING_PARAMS + LIST_PARAMS + INT_PARAMS
    chosen = rng.sample(names, rng.randint(0, 6))
    arguments: dict[str, Any] = {}
    bad = rng.random() < 0.8
    bad_count = rng.choice([1, 1, 1, 2, 3])
    bad_names = set(rng.sample(chosen, min(bad_count, len(chosen)))) if bad else set()
    for name in chosen:
        if name in STRING_PARAMS:
            arguments[name] = (
                pick_invalid_for_string(rng) if name in bad_names else valid_string(rng)
            )
        elif name in LIST_PARAMS:
            arguments[name] = (
                pick_invalid_for_list(rng) if name in bad_names else valid_list(rng)
            )
        else:
            arguments[name] = (
                pick_invalid_for_int(rng) if name in bad_names else valid_int(rng)
            )
    for _ in range(rng.choice([0, 0, 0, 1, 1, 2])):
        key = rng.choice(UNKNOWN)
        arguments[key] = rng.choice(
            [1, "v", [True], {"a": 1}, None, 1.5, *LONG_ASCII[-3:], *WIDE[:3]]
        )
    items = list(arguments.items())
    rng.shuffle(items)
    return dict(items)


def main() -> None:
    rng = random.Random(61)
    cases: list[dict[str, Any]] = []

    def add(arguments: dict[str, Any]) -> None:
        cases.append({"in": arguments, "out": run(arguments)})

    add({})
    add({"message": "hi"})
    for text in NUMBER_TEXT:
        add({"timeout": text})
    for number in [*INTS, *FLOATS, True, False, None]:
        add({"timeout_seconds": number})
    for value in [*LONG_ASCII, *WIDE]:
        add({"message": value})
        add({"tags": value})
        add({"timeout": value})
        add({"zzz": value})
    for container in CONTAINERS:
        add({"message": container})
        add({"options": container})
        add({"timeout": container})
        add({"unknown": container})
    for _ in range(1400):
        add(random_arguments(rng))
    write_vectors("mcp_pyerror", {"cases": cases})


if __name__ == "__main__":
    main()
