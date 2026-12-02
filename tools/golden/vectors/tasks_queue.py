"""Record vectors for the task queue: scripted sequences of operations.

Each scenario is a short story that a queue can live through: tasks come and go, answers
arrive, time passes, the process restarts. `_tasks_harness` plays it against the Python
`TaskQueue` and records what a caller sees after every step. The Rust replay plays the same
script on its queue.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _tasks_harness import record
from _util import write_vectors

START = 1767225600.25
LIMITS = {"max_extends": 3, "min_seconds": 10, "max_seconds": 300}


def add(
    task_id: str, prompt: str | dict[str, Any] = "prompt", **fields: Any
) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, **fields}


def step(op: str, **fields: Any) -> dict[str, Any]:
    return {"op": op, **fields}


def advance(seconds: float) -> dict[str, Any]:
    return step("advance", seconds=seconds)


def complete(task_id: str, result: dict[str, Any] | None = None) -> dict[str, Any]:
    default = {"user_input": "answer", "selected_options": [], "images": []}
    return step(
        "complete", task_id=task_id, result=default if result is None else result
    )


def extend(
    task_id: str, seconds: int, typing: int | None = None, **limits: int
) -> dict[str, Any]:
    return step(
        "extend",
        task_id=task_id,
        seconds=seconds,
        typing_max_extends=typing,
        **{**LIMITS, **limits},
    )


def scenario(
    name: str, steps: list[dict[str, Any]], max_tasks: int = 10, **extra: Any
) -> dict[str, Any]:
    return {
        "name": name,
        "max_tasks": max_tasks,
        "start": START,
        "steps": steps,
        **extra,
    }


def basics() -> dict[str, Any]:
    return scenario(
        "basics",
        [
            add("a", "first", options=["yes", "no"], defaults=[True, False]),
            add("b", "second"),
            add(
                "c",
                "third",
                placeholder="  type here  ",
                header="  a very long tab name here  ",
            ),
            step("get", task_id="a"),
            step("get", task_id="missing"),
            step("activate", task_id="b"),
            step("activate", task_id="b"),
            step("activate", task_id="missing"),
            complete(
                "b", {"user_input": "hi", "selected_options": ["x"], "images": []}
            ),
            complete("b"),
            step("activate", task_id="b"),
            complete("c"),
            step("observe"),
            advance(5),
            step("cleanup", age=10),
            advance(6),
            step("cleanup", age=10),
            step("remove", task_id="missing"),
            step("remove", task_id="a"),
            add("d"),
            add("e"),
            step("remove", task_id="d"),
            step("remove", task_id="e"),
            add("f"),
            complete("f"),
            step("clear_completed"),
            add("g"),
            add("h"),
            step("clear_all"),
            step("clear_all"),
        ],
    )


def promotion() -> dict[str, Any]:
    return scenario(
        "promotion",
        [
            add("a"),
            add("b"),
            add("c"),
            add("d"),
            complete("c"),
            step("activate", task_id="d"),
            complete("d"),
            step("remove", task_id="a"),
            step("remove", task_id="b"),
            add("e"),
            step("activate", task_id="e"),
            complete("a"),
            complete("e"),
            add("f"),
            add("g"),
            step("activate", task_id="g"),
            step("remove", task_id="f"),
            step("remove", task_id="g"),
        ],
    )


def cleanup_clocks() -> dict[str, Any]:
    return scenario(
        "cleanup_clocks",
        [
            add("a"),
            add("b"),
            add("c"),
            complete("a"),
            step("cleanup_throttled", age=10, throttle=30.0),
            step("cleanup_throttled", age=-1, throttle=30.0),
            advance(29.5),
            step("cleanup_throttled", age=-1, throttle=30.0),
            advance(0.5),
            step("cleanup_throttled", age=-1, throttle=30.0),
            add("d"),
            complete("d"),
            step("cleanup_throttled", age=-1, throttle=0.0),
            complete("b"),
            advance(10),
            step("cleanup", age=10),
            advance(0.000001),
            step("cleanup", age=10),
            advance(0.5),
            step("cleanup", age=0),
            complete("c"),
            step("cleanup", age=0),
            advance(0.1),
            advance(0.2),
            step("cleanup", age=0),
        ],
    )


def deadlines() -> dict[str, Any]:
    return scenario(
        "deadlines",
        [
            add("a", timeout=240),
            add("b", timeout=0),
            add("c", timeout=5),
            add("d", timeout=5000),
            add("e", timeout=-7),
            add("f", timeout=60, explicit=True),
            advance(30.5),
            step("observe"),
            advance(40),
            step("observe"),
            advance(150),
            step("observe"),
            advance(20),
            step("observe"),
            extend("a", 60),
            extend("a", 60),
            extend("a", 9),
            extend("a", 301),
            extend("a", 10),
            extend("a", 10),
            extend("b", 60),
            extend("zzz", 60),
            extend("c", 60, max_extends=0),
            extend("f", 300, typing=2),
            extend("f", 300, typing=2),
            extend("f", 300, typing=2),
            extend("f", 20, typing=0),
            extend("d", 100, min_seconds=200),
            step("freeze", task_id="a"),
            step("freeze", task_id="a"),
            step("freeze", task_id="b"),
            step("freeze", task_id="zzz"),
            step("observe"),
            complete("d"),
            extend("d", 60),
            step("freeze", task_id="d"),
            step("update_timeout_all", seconds=100),
            step("update_timeout_all", seconds=100),
            step("update_timeout_all", seconds=3),
            step("update_timeout_all", seconds=99999),
            step("update_timeout_all", seconds=0),
            step("update_timeout_all", seconds=-5),
            step("observe"),
        ],
    )


def typing_extends() -> dict[str, Any]:
    steps = [add("t", timeout=100)]
    for _ in range(4):
        steps.append(extend("t", 60, typing=3))
    for _ in range(4):
        steps.append(extend("t", 60))
    steps.append(extend("t", 60, typing=None, max_extends=10))
    return scenario("typing_extends", steps)


def limits() -> list[dict[str, Any]]:
    full = scenario(
        "queue_full",
        [
            add("a"),
            add("b"),
            add("c"),
            add("d"),
            add("a"),
            complete("a"),
            add("d"),
            add("a"),
            add("e"),
            step("cleanup", age=-1),
            add("a"),
            add("e"),
            complete("b"),
            complete("c"),
            complete("d"),
            add("x1"),
            add("x2"),
            add("x3"),
            add("x4"),
        ],
        max_tasks=3,
    )
    none = scenario("no_room", [add("a"), add("b")], max_tasks=0)
    one = scenario(
        "one_place",
        [add("a"), add("b"), complete("a"), add("b"), add("c"), remove_all()],
        max_tasks=1,
    )
    return [full, none, one]


def remove_all() -> dict[str, Any]:
    return step("clear_all")


def oversize() -> dict[str, Any]:
    mib = 1024 * 1024

    def big(unit: str, count: int, task_id: str) -> list[dict[str, Any]]:
        return [add(task_id, {"repeat": [unit, count]}), step("clear_all")]

    steps: list[dict[str, Any]] = []
    steps += big("a", 6 * mib, "six")
    steps += big("a", 6 * mib + 1, "six1")
    steps += big("a", 10 * mib, "ten")
    steps += big("a", 10 * mib + 1, "ten1")
    steps += big("\u4e2d", 3_495_253, "cjk_in")
    steps += big("\u4e2d", 3_495_254, "cjk_out")
    steps += big("\U0001f600", 2_621_440, "emoji_in")
    steps += big("\U0001f600", 2_621_441, "emoji_out")
    steps += big("\u00e9", 1_572_864, "latin_warn")
    steps += big("\u00e9", 5_242_881, "latin_out")
    steps += [add("small", "ok")]
    return scenario("oversize_prompt", steps)


def text_fields() -> dict[str, Any]:
    pad = "\u00a0\t \u3000"
    return scenario(
        "text_fields",
        [
            add("a", placeholder=f"{pad}hello{pad}", header=f"{pad}tab{pad}"),
            add("b", placeholder="   ", header=""),
            add("c", placeholder="p" * 250, header="h" * 40),
            add("d", placeholder="\u4e2d" * 201, header="\u4e2d" * 17),
            add("e", header="\U0001f600" * 17, placeholder="\U0001f600" * 201),
            add("f", placeholder="x\u0301" * 150, header="e\u0301" * 20),
            add("g", prompt="", options=[], defaults=[]),
            add(
                "h",
                prompt=" padded prompt\n",
                options=["a", "", "\u00e9"],
                defaults=[False],
            ),
            add(
                "i",
                images=[
                    None,
                    {"mime": "image/png", "size": 3},
                    {"mime": "image/gif", "size": 0},
                ],
            ),
        ],
    )


def empty_ids() -> dict[str, Any]:
    return scenario(
        "empty_ids",
        [
            add("", "empty id first"),
            add("a"),
            step("observe"),
            step("activate", task_id="a"),
            step("activate", task_id=""),
            step("activate", task_id=""),
            complete("a"),
            complete(""),
            add("b"),
            add(""),
            step("remove", task_id=""),
            add("c"),
            add("", "again"),
            step("remove", task_id="c"),
            step("observe"),
            step("restart"),
            step("clear_all"),
        ],
    )


def persistence() -> dict[str, Any]:
    return scenario(
        "persistence",
        [
            step("observe"),
            add(
                "a",
                "first",
                options=["x"],
                defaults=[True],
                placeholder="ph",
                header="tab",
                timeout=120,
            ),
            add("b", "second", timeout=0),
            add("c", "third", explicit=True, timeout=30),
            advance(10),
            step("restart"),
            advance(5.5),
            complete("a", {"user_input": "done", "selected_options": [], "images": []}),
            step("restart"),
            step("activate", task_id="c"),
            step("restart"),
            extend("c", 60),
            step("restart"),
            step("freeze", task_id="b"),
            step("update_timeout_all", seconds=50),
            step("restart"),
            complete("b"),
            complete("c"),
            step("observe"),
            step("restart"),
            step("observe"),
            add("d", "after restart"),
            step("remove", task_id="d"),
            step("observe"),
            step("restart"),
            add("e", "emoji \U0001f600 text", options=["\u00e9", "\u4e2d"]),
            step("clear_all"),
            step("restart"),
        ],
    )


def persistence_loops() -> dict[str, Any]:
    loop = {"loop_id": "L1", "objective": "make it work", "criteria": "tests pass"}
    return scenario(
        "persistence_loops",
        [
            add("a", **loop, phase="plan", iteration="round 1", header="loop"),
            add("b", loop_id="L1", phase="build", iteration="round 2"),
            complete(
                "a",
                {
                    "user_input": "continue",
                    "selected_options": ["ok"],
                    "images": [{"x": 1}],
                },
            ),
            step("restart"),
            add("c", loop_id="L1", iteration="round 3"),
            complete("b", {"feedback": "from feedback", "images": "none"}),
            step("restart"),
            add("d", loop_id="L2", objective="other"),
            complete("c"),
            step("restart"),
            step("clear_completed"),
            step("remove", task_id="d"),
            step("restart"),
            step("clear_all"),
            step("restart"),
        ],
    )


def loops_carry() -> dict[str, Any]:
    return scenario(
        "loops_carry",
        [
            add(
                "t1",
                loop_id="L",
                objective="O1",
                criteria="C1",
                phase="p1",
                iteration="i1",
            ),
            advance(3),
            add("t2", loop_id="L", objective="O2"),
            advance(7),
            complete("t1"),
            add("t3", loop_id="L"),
            add("t5", loop_id="L", objective="O5"),
            add("t6", loop_id="L"),
            step("remove", task_id="t1"),
            step("remove", task_id="t2"),
            step("remove", task_id="t3"),
            step("remove", task_id="t5"),
            step("remove", task_id="t6"),
            add("t7", loop_id="L"),
            add("t8", loop_id="  L  ", objective="  spaced  "),
            add("t9", loop_id="L", objective="   ", criteria=""),
            add("u1", loop_id="M"),
            add("u2", loop_id="M", objective="m-objective"),
            add("u3", loop_id="M", objective="m-newer"),
            add("u4", loop_id="M"),
            step("observe"),
            add(
                "v1",
                loop_id="x" * 70,
                objective="o" * 600,
                criteria="c" * 600,
                phase="p" * 40,
                iteration="i" * 40,
            ),
            add("v2", loop_id="\u4e2d" * 70),
            complete("v1"),
            complete("v2"),
            complete("u1"),
            add("w1", loop_id="M"),
        ],
    )


def odd_results() -> dict[str, Any]:
    results: list[Any] = [
        {"user_input": "plain", "selected_options": ["a", "b"], "images": [1, 2]},
        {"user_input": "", "feedback": "fallback text"},
        {"user_input": None, "feedback": None},
        {"user_input": 0, "feedback": 5},
        {"user_input": 12},
        {"user_input": 1.5, "selected_options": [1, 2.5, None, True, False]},
        {
            "user_input": ["list", 1, None],
            "selected_options": [["n", "'q'"], {"k": "v", "n": None}],
        },
        {"user_input": {"a": [1, {"b": "it's"}]}, "selected_options": "not a list"},
        {"user_input": True, "selected_options": [], "images": "not a list"},
        {"user_input": "u" * 300, "selected_options": ["s" * 300, "\u4e2d" * 250]},
        {
            "user_input": "\u00e9\U0001f600\u4e2d" * 100,
            "selected_options": ["\U0001f600" * 201],
        },
        {"selected_options": None, "images": None},
        {},
        {
            "user_input": "quote ' and \" both",
            "selected_options": ["it's", 'say "x"', "both ' and \""],
        },
        {
            "user_input": "ctrl \x00\x07\x1b\x7f \u0080 \u00a0 \u2028 \u200b end",
            "selected_options": ["\ud7ff\ue000\U0010ffff"],
        },
        {
            "user_input": "tab\tnew\nret\r",
            "selected_options": ["\\back", "uni\u0301"],
            "auto_resubmit": True,
        },
        {"user_input": 3, "selected_options": [-0.5, 100.0, 0.0, 12345678, -1]},
    ]
    steps: list[dict[str, Any]] = []
    for index, result in enumerate(results):
        task_id = f"r{index}"
        steps.append(add(task_id, loop_id="L", iteration=f"i{index}"))
        steps.append(complete(task_id, result))
    return scenario("odd_results", steps, max_tasks=3)


def loops_rounds_cap() -> dict[str, Any]:
    steps: list[dict[str, Any]] = []
    for index in range(55):
        steps.append(
            add(
                f"c{index}", loop_id="cap", objective=f"o{index}", iteration=f"i{index}"
            )
        )
        steps.append(complete(f"c{index}", {"user_input": f"answer {index}"}))
        steps.append(advance(0.25))
    steps.append(step("restart"))
    return scenario("loops_rounds_cap", steps, max_tasks=2, digest=True)


def loops_cap() -> dict[str, Any]:
    steps: list[dict[str, Any]] = []
    for index in range(23):
        loop_id = f"loop{index % 22}"
        steps.append(add(f"k{index}", loop_id=loop_id, objective=f"obj {index}"))
        steps.append(complete(f"k{index}", {"user_input": f"u{index}"}))
        steps.append(advance(1))
    steps.append(step("restart"))
    steps.append(add("live-only", loop_id="live"))
    steps.append(
        add(
            "live-two",
            loop_id="live",
            objective="live objective",
            criteria="live criteria",
        )
    )
    return scenario("loops_cap", steps, max_tasks=2, digest=True)


def scenarios() -> list[dict[str, Any]]:
    return [
        basics(),
        promotion(),
        cleanup_clocks(),
        deadlines(),
        typing_extends(),
        *limits(),
        oversize(),
        text_fields(),
        empty_ids(),
        persistence(),
        persistence_loops(),
        loops_carry(),
        odd_results(),
        loops_rounds_cap(),
        loops_cap(),
    ]


def main() -> None:
    data = {"python": sys.version.split()[0], "scenarios": record(scenarios())}
    write_vectors("tasks_queue", data)


if __name__ == "__main__":
    main()
