"""Record vectors for the task queue: restoring from a snapshot file.

A scenario starts with files in the data directory, opens the queue on them, and records the
state right after opening. That state shows what the restore kept, dropped, coerced and
renamed. Some scenarios go on with a few steps to show what a restored queue does next.

Three kinds of files appear. The first kind was written by the Python queue itself: the
recorder plays a script, reads `tasks.json` and uses its text as input. The second kind is
hand-made and valid in one detail at a time, so that one field decides each outcome. The third
kind is damaged: cut off, binary, or the wrong shape.
"""

from __future__ import annotations

import json
import sys
from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _tasks_harness import Run, record
from _tasks_script import START, add, advance, complete, step
from _util import write_vectors

SNAPSHOT = "tasks.json"
MISSING: Any = object()


def stamp(offset: float = 0.0, zone: str = "utc") -> str:
    """An ISO time `offset` seconds after the scenario start."""
    moment = datetime.fromtimestamp(START + offset, UTC)
    if zone == "naive":
        return moment.replace(tzinfo=None).isoformat()
    if zone == "east":
        return moment.astimezone(timezone(timedelta(hours=9))).isoformat()
    return moment.isoformat()


def item(task_id: Any = "t", **fields: Any) -> dict[str, Any]:
    """A valid task entry. A field set to `MISSING` is left out."""
    entry: dict[str, Any] = {
        "task_id": task_id,
        "prompt": "prompt",
        "predefined_options": None,
        "predefined_options_defaults": None,
        "auto_resubmit_timeout": 240,
        "auto_resubmit_timeout_explicit": False,
        "created_at": stamp(-10),
        "status": "pending",
        "feedback_placeholder": None,
        "header_label": None,
        "loop_id": None,
        "loop_objective": None,
        "loop_phase": None,
        "success_criteria": None,
        "iteration_label": None,
    }
    for key, value in fields.items():
        if value is MISSING:
            del entry[key]
        else:
            entry[key] = value
    if task_id is MISSING:
        del entry["task_id"]
    return entry


def snapshot(tasks: Any = (), **top: Any) -> str:
    """A valid snapshot file. A field set to `MISSING` is left out, and so is `tasks`."""
    data: dict[str, Any] = {
        "version": 1,
        "active_task_id": None,
        "tasks": [] if tasks == () else tasks,
        "loop_history": {},
        "saved_at": stamp(-5),
    }
    for key, value in top.items():
        if value is MISSING:
            del data[key]
        else:
            data[key] = value
    if tasks is MISSING:
        del data["tasks"]
    return json.dumps(data, ensure_ascii=False, separators=(",", ":"))


def restore(
    name: str,
    text: str | None = None,
    steps: list[dict[str, Any]] | None = None,
    **extra: Any,
) -> dict[str, Any]:
    files = {SNAPSHOT: text} if text is not None else {}
    return {
        "name": name,
        "max_tasks": extra.pop("max_tasks", 10),
        "start": START,
        "files": files,
        "steps": [step("observe")] if steps is None else steps,
        **extra,
    }


def written_by_python(steps: list[dict[str, Any]], max_tasks: int = 10) -> str:
    """The snapshot text that the Python queue leaves after a script."""
    run = Run({"max_tasks": max_tasks, "start": START - 100, "steps": []})
    try:
        for op in steps:
            run.step(op, last=False)
        return (run.directory / SNAPSHOT).read_text(encoding="utf-8")
    finally:
        run.close()


def python_files() -> list[dict[str, Any]]:
    busy = [
        add(
            "a",
            "first question",
            options=["yes", "no"],
            defaults=[True, False],
            placeholder="  type here ",
            header="tab one",
            timeout=120,
        ),
        add("b", "second\nquestion", timeout=30, explicit=True),
        add(
            "c",
            "third \u591a\u5b57\u8282",
            loop_id="L1",
            objective="ship it",
            phase="review",
            criteria="tests pass",
            iteration="round 2",
        ),
        advance(12.5),
        step("activate", task_id="b"),
        advance(0.75),
    ]
    with_loops = [
        add("l1", loop_id="L1", objective="ship it", criteria="tests pass"),
        advance(3),
        complete("l1", {"user_input": "looks fine", "selected_options": ["ok"]}),
        add("l2", loop_id="L1", iteration="round 2"),
        advance(4),
        complete("l2", {"user_input": "x" * 300, "images": [{}, {}]}),
        add("m1", loop_id="M", objective="other"),
        advance(1),
        complete("m1", {"feedback": "fb"}),
        add("live", "still open", loop_id="L1"),
    ]
    ledger_only = with_loops[:-1]
    frozen = [
        add("f", "frozen one", timeout=60),
        step("freeze", task_id="f"),
        add("g", "plain", timeout=45),
        advance(5),
    ]
    follow = [
        step("observe"),
        complete("a", {"user_input": "done"}),
        add("n", "new one"),
        advance(300),
        step("restart"),
    ]
    return [
        restore("python_busy", written_by_python(busy), follow),
        restore("python_loops", written_by_python(with_loops), follow),
        restore("python_ledger_only", written_by_python(ledger_only), follow),
        restore("python_frozen", written_by_python(frozen), follow),
    ]


def top_level() -> list[dict[str, Any]]:
    valid = snapshot([item("a")])
    forms: dict[str, str] = {
        "empty": "",
        "blank": " \n\t ",
        "unicode_blank": "\u00a0\u2003",
        "list": "[]",
        "null": "null",
        "number": "5",
        "string": '"x"',
        "empty_object": "{}",
        "cut_off": valid[: len(valid) // 2],
        "garbage": "not json at all",
        "bom": "\ufeff" + valid,
        "trailing_comma": '{"version":1,"tasks":[],}',
        "trailing_text": valid + " extra",
        "tasks_null": snapshot(None),
        "tasks_dict": snapshot({"a": item("a")}),
        "tasks_string": snapshot("a"),
        "tasks_missing": snapshot(MISSING),
        "valid_tail_newline": valid + "\n",
    }
    scenarios = [
        restore(f"top/{label}", text, [step("observe"), add("n"), step("restart")])
        for label, text in forms.items()
    ]
    scenarios.append(
        {
            **restore("top/not_utf8", None, [step("observe"), add("n")]),
            "files_b64": {SNAPSHOT: "gP9hYmM="},
        }
    )
    scenarios.append(
        restore(
            "top/missing",
            None,
            [step("observe"), add("n"), step("restart")],
        )
    )
    return scenarios


def version_forms() -> list[dict[str, Any]]:
    forms = {
        "int": 1,
        "float": 1.0,
        "bool": True,
        "string": "1",
        "two": 2,
        "zero": 0,
        "false": False,
        "float_other": 1.5,
        "null": None,
        "list": [1],
        "dict": {"v": 1},
        "missing": MISSING,
    }
    return [
        restore(f"version/{label}", snapshot([item("a")], version=value))
        for label, value in forms.items()
    ]


def saved_at_forms() -> list[dict[str, Any]]:
    forms = {
        "fresh": stamp(-5),
        "missing": MISSING,
        "null": None,
        "empty": "",
        "zero": 0,
        "false": False,
        "bad": "not a date",
        "naive": stamp(-5, "naive"),
        "int": 5,
        "true": True,
        "list": ["x"],
        "dict": {"a": 1},
        "future": stamp(3600),
        "past": stamp(-86400 * 40),
        "east": stamp(-5, "east"),
        "z": "2025-12-31T23:59:50Z",
        "date_only": "2025-12-31",
    }
    return [
        restore(
            f"saved_at/{label}",
            snapshot([item("a"), item("b")], saved_at=value),
            [step("observe"), add("n"), step("restart")],
        )
        for label, value in forms.items()
    ]


def active_forms() -> list[dict[str, Any]]:
    tasks = [item("a"), item("b"), item("done", status="completed"), item("c")]
    forms = {
        "second": "b",
        "first": "a",
        "unknown": "zz",
        "empty": "",
        "null": None,
        "missing": MISSING,
        "completed_item": "done",
        "int": 5,
        "true": True,
        "float": 1.5,
        "empty_list": [],
        "list": ["a"],
        "empty_dict": {},
        "dict": {"a": 1},
        "padded": " b ",
    }
    scenarios = [
        restore(
            f"active/{label}",
            snapshot(tasks, active_task_id=value),
            [step("observe"), add("n"), step("restart")],
        )
        for label, value in forms.items()
    ]
    scenarios.append(
        restore(
            "active/no_tasks_but_id",
            snapshot([], active_task_id="a"),
            [step("observe"), add("n")],
        )
    )
    return scenarios


def many(label: str, items: list[Any], **top: Any) -> dict[str, Any]:
    return restore(label, snapshot(items, **top), [step("observe"), add("n")])


def task_forms() -> list[dict[str, Any]]:
    ids = [
        item("ok"),
        item("has space"),
        item("\u591a\u5b57\u8282"),
        item(" "),
        item(5),
        item(1.5),
        item(True),
        item([]),
        item(["x"]),
        item({}),
        item({"a": 1}),
        item(None),
        item(""),
        item(MISSING),
        item("empty_prompt", prompt=""),
        item("blank_prompt", prompt="  "),
        item("int_prompt", prompt=5),
        item("list_prompt", prompt=["p"]),
        item("dict_prompt", prompt={"a": 1}),
        item("null_prompt", prompt=None),
        item("true_prompt", prompt=True),
        item("missing_prompt", prompt=MISSING),
        item("huge_prompt", prompt="h" * 100_000),
        5,
        "x",
        None,
        [],
        True,
        ["task_id"],
    ]
    statuses = [
        item(f"s{index}", status=value)
        for index, value in enumerate(
            [
                "completed",
                "Completed",
                " completed",
                "COMPLETED",
                "active",
                "pending",
                "removed",
                "whatever",
                "",
                5,
                None,
                ["completed"],
                True,
                MISSING,
            ]
        )
    ]
    options = [
        item(f"o{index}", predefined_options=value)
        for index, value in enumerate(
            [
                MISSING,
                None,
                [],
                ["a"],
                ["a", 1],
                [1],
                "abc",
                {"a": 1},
                [None],
                [["a"]],
                [True],
                ["  spaced  ", ""],
                7,
                ["\u591a", "x y"],
            ]
        )
    ]
    defaults_values: list[Any] = [
        MISSING,
        None,
        [],
        [True, False],
        [1, 0],
        [2],
        [-1],
        [1.0, 0.0],
        [0.5],
        [None],
        [[True]],
        ["maybe"],
        "true",
        7,
        {"a": 1},
    ]
    defaults_values += [
        [text]
        for text in [
            "true",
            "false",
            "True",
            "FALSE",
            "tRuE",
            "yes",
            "NO",
            "on",
            "Off",
            "1",
            "0",
            "t",
            "f",
            "T",
            "Y",
            "n",
            " true ",
            "",
            "2",
            "-1",
            "1.0",
            "none",
        ]
    ]
    defaults = [
        item(f"d{index}", predefined_options_defaults=value)
        for index, value in enumerate(defaults_values)
    ]
    timeouts_values: list[Any] = [
        MISSING,
        None,
        0,
        -5,
        10,
        3600,
        3601,
        100_000,
        100.0,
        100.5,
        -0.0,
        0.0,
        2.5e2,
        True,
        False,
        [1],
        {},
        "",
        "abc",
        "300",
        " 300 ",
        "+5",
        "-5",
        "1_000",
        "1__0",
        "_1",
        "1_",
        "3e2",
        "0x10",
        "12.0",
        "12.5",
        "12.",
        ".5",
        "\u0661\u0662\u0663",
        "\u00a07\u00a0",
        "\t9\n",
        "007",
        "-0",
        "1e2",
        9_007_199_254_740_993,
        2**62,
        2**62 + 1,
        -(2**63),
        1.0e15,
        -1.0e15,
    ]
    timeouts = [
        item(f"t{index}", auto_resubmit_timeout=value)
        for index, value in enumerate(timeouts_values)
    ]
    explicit = [
        item(f"e{index}", auto_resubmit_timeout_explicit=value)
        for index, value in enumerate(
            [
                True,
                False,
                0,
                1,
                2,
                "",
                "false",
                "0",
                [],
                [0],
                {},
                {"a": 1},
                None,
                MISSING,
                0.0,
                0.1,
            ]
        )
    ]
    return [
        many("tasks/ids_and_prompts", ids),
        many("tasks/statuses", statuses),
        many("tasks/options", options),
        many("tasks/defaults", defaults),
        many("tasks/timeouts", timeouts),
        many("tasks/explicit", explicit),
    ]


def text_forms() -> list[dict[str, Any]]:
    limits = {
        "feedback_placeholder": 200,
        "header_label": 16,
        "loop_id": 64,
        "loop_objective": 500,
        "loop_phase": 32,
        "success_criteria": 500,
        "iteration_label": 32,
    }
    scenarios = []
    for field, limit in limits.items():
        values: list[Any] = [
            MISSING,
            None,
            "",
            "   ",
            "\t\n",
            "\u00a0",
            "\u3000x\u3000",
            "  keep inner  space  ",
            "\x1c\x1d\x1e\x1f\x85\u2028 x \u2029",
            "\ufeff x",
            "\u200b x \u200b",
            "a" * limit,
            "a" * (limit + 1),
            "  " + "a" * limit + "  ",
            "\u591a" * (limit + 1),
            "\U0001f600" * (limit + 1),
            "e\u0301" * (limit + 1),
            5,
            True,
            ["x"],
            {"a": 1},
        ]
        items = [
            item(f"{field[:3]}{index}", **{field: value})
            for index, value in enumerate(values)
        ]
        scenarios.append(many(f"text/{field}", items))
    return scenarios


def created_forms() -> list[dict[str, Any]]:
    forms: dict[str, Any] = {
        "utc_offset": stamp(-10),
        "z": "2025-12-31T23:59:50Z",
        "micros": "2025-12-31T23:59:50.123456+00:00",
        "short_fraction": "2025-12-31T23:59:50.5Z",
        "long_fraction": "2025-12-31T23:59:50.1234567Z",
        "comma_fraction": "2025-12-31T23:59:50,5Z",
        "space": "2025-12-31 23:59:50+00:00",
        "basic": "20251231T235950Z",
        "east": "2026-01-01T08:59:50+09:00",
        "west": "2025-12-31T18:29:50-05:30",
        "offset_seconds": "2025-12-31T23:59:50+00:00:30",
        "week": "2025-W53-3T23:59:50Z",
        "no_seconds": "2025-12-31T23:59Z",
        "hour_only": "2025-12-31T23Z",
        "future": stamp(3600),
        "far_past": "2000-01-01T00:00:00Z",
        "year_one": "0001-01-01T00:00:00+00:00",
        "year_one_east": "0001-01-01T00:00:00+01:00",
        "year_max": "9999-12-31T23:59:59.999999+00:00",
        "year_max_west": "9999-12-31T23:59:59-01:00",
        "naive": stamp(-10, "naive"),
        "date_only": "2025-12-31",
        "empty": "",
        "garbage": "garbage",
        "int": 5,
        "null": None,
        "list": [],
        "true": True,
        "missing": MISSING,
        "hour_24": "2025-12-31T24:00:00Z",
        "leap_day": "2024-02-29T12:00:00Z",
        "not_leap": "2025-02-29T12:00:00Z",
        "second_60": "2025-12-31T23:59:60Z",
        "padded": " 2025-12-31T23:59:50Z",
    }
    items = [
        item(f"c{index}", created_at=value)
        for index, value in enumerate(forms.values())
    ]
    labels = list(forms)
    scenario = many("created_at/forms", items)
    scenario["labels"] = labels
    return [scenario]


def duplicates_and_limits() -> list[dict[str, Any]]:
    twice = [
        item("a", prompt="first"),
        item("b"),
        item("a", prompt="second", created_at=stamp(-100)),
        item("c"),
    ]
    crowd = [item(f"t{index}", prompt=f"p{index}") for index in range(12)]
    return [
        many("dupes/same_id_twice", twice, active_task_id="a"),
        restore(
            "dupes/over_max_tasks",
            snapshot(crowd, active_task_id="t5"),
            [
                step("observe"),
                add("n"),
                complete("t5", {"user_input": "x"}),
                add("n"),
                step("cleanup", age=-1),
                add("n2"),
            ],
            max_tasks=3,
        ),
    ]


def clock_skew() -> list[dict[str, Any]]:
    tasks = [
        item("future", created_at=stamp(600)),
        item("now", created_at=stamp(0)),
        item("young", created_at=stamp(-5), auto_resubmit_timeout=30),
        item("edge", created_at=stamp(-30), auto_resubmit_timeout=30),
        item("past", created_at=stamp(-31), auto_resubmit_timeout=30),
        item("old", created_at=stamp(-5000)),
        item("none", created_at=stamp(-5000), auto_resubmit_timeout=0),
    ]
    steps = [
        step("observe"),
        advance(0.5),
        step("observe"),
        advance(40),
        step("observe"),
    ]
    return [
        restore("skew/ages", snapshot(tasks, saved_at=stamp(-1)), steps),
        restore("skew/saved_in_future", snapshot(tasks, saved_at=stamp(7200)), steps),
    ]


def loop_forms() -> list[dict[str, Any]]:
    def bucket(**fields: Any) -> dict[str, Any]:
        base = {
            "loop_id": "x",
            "objective": "goal",
            "success_criteria": "done",
            "updated_at": stamp(-50),
            "rounds": [{"task_id": "r1", "verdict": {"user_input": "ok"}}],
        }
        base.update(fields)
        return base

    forms: dict[str, Any] = {
        "list": [],
        "null": None,
        "string": "x",
        "empty": {},
        "blank_ids": {"": bucket(), " ": bucket(), "\t": bucket(), "ok": bucket()},
        "unicode_blank_id": {"\u00a0": bucket(), "\u3000a": bucket()},
        "non_dict_buckets": {
            "a": 5,
            "b": "x",
            "c": None,
            "d": [],
            "e": bucket(),
        },
        "rounds_filter": {
            "a": {"rounds": [{"n": 1}, 5, "x", None, [], {"n": 2}, True, {"n": 3}]}
        },
        "rounds_not_list": {
            "a": {"rounds": "x"},
            "b": {"rounds": {"n": 1}},
            "c": {},
            "d": {"rounds": None},
        },
        "rounds_trim": {"a": {"rounds": [{"n": index} for index in range(60)]}},
        "rounds_exact": {"a": {"rounds": [{"n": index} for index in range(50)]}},
        "loops_trim": {
            f"l{index:02d}": {"rounds": [{"n": index}]} for index in range(25)
        },
        "loops_exact": {
            f"l{index:02d}": {"rounds": [{"n": index}]} for index in range(20)
        },
        "text_forms": {
            "a": {"objective": "  padded  ", "success_criteria": 5},
            "b": {"objective": "o" * 600, "success_criteria": "c" * 600},
            "c": {"objective": "", "success_criteria": "   "},
            "d": {"objective": ["x"], "success_criteria": None},
        },
        "updated_forms": {
            "a": {"updated_at": 5, "rounds": []},
            "b": {"updated_at": None},
            "c": {"updated_at": "garbage"},
            "d": {"updated_at": ["x"]},
            "e": {"updated_at": {"k": 1}},
            "f": {"rounds": []},
        },
        "extra_keys": {"a": bucket(extra="dropped", loop_id="other")},
        "odd_values": {
            "a": {
                "rounds": [
                    {
                        "float": 0.1,
                        "big": 1e16,
                        "small": 1e-7,
                        "neg_zero": -0.0,
                        "whole": 2.0,
                        "u64": 12345678901234567890,
                        "i64": -9223372036854775808,
                        "exp": 1.7976931348623157e308,
                        "tiny": 5e-324,
                        "text": 'a\u00fc\u2028\u2029\x00\x1f\x7f\U0001f600"\\/',
                        "nested": {"list": [1, 2.5, None, True, False, "x"], "d": {}},
                        "empty_list": [],
                    }
                ]
            }
        },
        "order": {
            "zeta": bucket(),
            "alpha": bucket(),
            "mid": bucket(),
        },
    }
    steps = [
        step("observe"),
        add("n1", loop_id="a", objective="new goal"),
        step("observe"),
        complete("n1", {"user_input": "round"}),
        add("n2", loop_id="live-only"),
        step("restart"),
    ]
    return [
        restore(f"loops/{label}", snapshot([], loop_history=value), steps)
        for label, value in forms.items()
    ]


def quarantine() -> list[dict[str, Any]]:
    damaged = "{broken"
    steps = [
        step("observe"),
        add("a"),
        step("write_file", name=SNAPSHOT, text=damaged),
        step("restart"),
        step("write_file", name=SNAPSHOT, text="[not json"),
        step("restart"),
        advance(1),
        step("write_file", name=SNAPSHOT, text="still broken"),
        step("restart"),
        add("b"),
        step("restart"),
    ]
    return [
        restore("quarantine/repeated", damaged, steps),
        restore(
            "quarantine/name_taken",
            damaged,
            [step("observe"), add("a")],
            files={
                SNAPSHOT: damaged,
                "tasks.json.corrupt-20260101T000000Z": "an earlier corpse",
            },
        ),
    ]


def scenarios() -> list[dict[str, Any]]:
    return [
        *python_files(),
        *top_level(),
        *version_forms(),
        *saved_at_forms(),
        *active_forms(),
        *task_forms(),
        *text_forms(),
        *created_forms(),
        *duplicates_and_limits(),
        *clock_skew(),
        *loop_forms(),
        *quarantine(),
    ]


def main() -> None:
    data = {"python": sys.version.split()[0], "scenarios": record(scenarios())}
    write_vectors("tasks_restore", data)


if __name__ == "__main__":
    main()
