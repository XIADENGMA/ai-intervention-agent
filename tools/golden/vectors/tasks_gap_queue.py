"""Record the queue scripts of the Python tests that no earlier vector followed step by step.

Each scenario replays the calls of one test case on the Python `TaskQueue` with the exact
values the test uses, and `_tasks_harness` records what a caller can see after every call.
A test that slept to separate two timestamps advances the fake clock instead. The files are
`tests/test_loop_context_carries_over_r803.py`, `tests/test_feat_loop_engineering_p1.py`,
`tests/test_typing_extension_keeps_the_task_alive_r883.py`,
`tests/test_feat_countdown_extend.py`, `tests/test_feat_mining3_header_chip.py` and
`tests/test_task_timeout_explicit_guard_r702.py`.

The vector also holds the constants those tests import, so a Rust test can compare its own.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _tasks_harness import Run, record
from _tasks_script import add, advance, complete, extend, scenario, step
from _util import write_vectors

from ai_intervention_agent import runtime_constants, task_constants
from ai_intervention_agent import server_feedback as sf
from ai_intervention_agent.web_ui_routes import task as task_routes

TYPING = task_routes.COUNTDOWN_TYPING_EXTENDS_MAX
MAX_EXTENDS = task_routes.COUNTDOWN_EXTENDS_MAX
SECONDS_MIN = task_routes.COUNTDOWN_EXTEND_SECONDS_MIN
SECONDS_MAX = task_routes.COUNTDOWN_EXTEND_SECONDS_MAX
LOOP_TEXT = task_constants.LOOP_TEXT_MAX_LENGTH
LOOP_ID = task_constants.LOOP_ID_MAX_LENGTH
MAX_LOOPS = task_constants.LOOP_HISTORY_MAX_LOOPS
MAX_ROUNDS = task_constants.LOOP_HISTORY_MAX_ROUNDS
VERDICT = task_constants.LOOP_VERDICT_MAX_LENGTH
CLOCK_GAP = 0.05
CALL_TIME = 0.001
CLEANUP_WAIT = 0.01
STAMP = "2026-01-01T00:00:00.123456+00:00"


def result(
    text: str = "ok", options: list[str] | None = None, images: int = 0
) -> dict[str, Any]:
    """`_result` of the loop tests: the answer a person sends."""
    return {
        "user_input": text,
        "selected_options": options or [],
        "images": [{"data": "x" * 10}] * images,
    }


def ticked(steps: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """The steps with the time that the real calls take.

    The tests run on the wall clock, where two calls never share a timestamp and where
    `cleanup_completed_tasks(age_seconds=0)` finds a task that completed a moment ago. The fake
    clock stands still, so the script lets a millisecond pass after every `add` and `complete`
    and ten before a cleanup.
    """
    out: list[dict[str, Any]] = []
    for item in steps:
        if item["op"] == "cleanup" and item["age"] == 0:
            out.append(advance(CLEANUP_WAIT))
        out.append(item)
        if item["op"] in ("add", "complete"):
            out.append(advance(CALL_TIME))
    return out


def make(name: str, steps: list[dict[str, Any]], **extra: Any) -> dict[str, Any]:
    return scenario(name, ticked(steps), **extra)


def memory(name: str, steps: list[dict[str, Any]], **extra: Any) -> dict[str, Any]:
    """A queue without a file, as `TaskQueue(persist_path=None)`."""
    return make(name, steps, persist="none", **extra)


def legacy_snapshot(task: dict[str, Any], active: str) -> str:
    """The text of a snapshot written by an older version, as the tests build it."""
    return json.dumps(
        {
            "version": 1,
            "active_task_id": active,
            "saved_at": STAMP,
            "tasks": [{**task, "created_at": STAMP, "status": "pending"}],
        }
    )


def snapshot_after(prefix: dict[str, Any]) -> dict[str, Any]:
    """The snapshot file that the steps of `prefix` leave behind, parsed."""
    run = Run(prefix)
    try:
        for index, op in enumerate(prefix["steps"]):
            run.step(op, last=index == len(prefix["steps"]) - 1)
        return json.loads((run.directory / "tasks.json").read_text(encoding="utf-8"))
    finally:
        run.close()


# ---------------------------------------------------------------- r803: the loop text carries over


def carried(name: str, steps: list[dict[str, Any]], **extra: Any) -> dict[str, Any]:
    return memory(f"r803_{name}", steps, max_tasks=50, **extra)


def r803_in_memory() -> list[dict[str, Any]]:
    omitted: list[Any] = [None, "", "   ", "\n\t", 0, 12345, ["list"], {"k": "v"}]
    scenarios = [
        carried(
            "round_two",
            [
                add(
                    "r1",
                    "p",
                    loop_id="lp",
                    objective="make the tests pass",
                    criteria="all green",
                ),
                complete("r1", result()),
                add("r2", "p", loop_id="lp", phase="verify"),
                step("get", task_id="r2"),
            ],
        ),
        carried(
            "waiting_round",
            [
                add("r1", "p", loop_id="lp", objective="obj", criteria="crit"),
                add("r2", "p", loop_id="lp"),
                step("get", task_id="r2"),
            ],
        ),
        carried(
            "ledger_after_cleanup",
            [
                add("r1", "p", loop_id="lp", objective="obj", criteria="crit"),
                complete("r1", result()),
                step("cleanup", age=0),
                step("get", task_id="r1"),
                add("r2", "p", loop_id="lp"),
                step("get", task_id="r2"),
            ],
        ),
        carried(
            "many_rounds",
            [
                add("r0", "p", loop_id="lp", objective="obj-0"),
                *[
                    op
                    for index in range(1, 6)
                    for op in (
                        complete(f"r{index - 1}", result()),
                        step("cleanup", age=0),
                        add(f"r{index}", "p", loop_id="lp"),
                        step("get", task_id=f"r{index}"),
                    )
                ],
            ],
        ),
        carried(
            "explicit_wins",
            [
                add("r1", "p", loop_id="lp", objective="old objective"),
                complete("r1", result()),
                add(
                    "r2",
                    "p",
                    loop_id="lp",
                    objective="new objective",
                    criteria="new criteria",
                ),
                step("get", task_id="r2"),
                add("r3", "p", loop_id="lp"),
                step("get", task_id="r3"),
            ],
        ),
        carried(
            "each_field_alone",
            [
                add("r1", "p", loop_id="lp", objective="obj", criteria="crit-1"),
                add("r2", "p", loop_id="lp", criteria="crit-2"),
                step("get", task_id="r2"),
                add("r3", "p", loop_id="lp", objective="obj-3"),
                step("get", task_id="r3"),
            ],
        ),
        carried(
            "newest_round_wins",
            [
                add("r1", "p", loop_id="lp", objective="v1"),
                add("r2", "p", loop_id="lp", objective="v2"),
                add("r3", "p", loop_id="lp"),
                step("get", task_id="r3"),
            ],
        ),
        carried(
            "newer_than_the_ledger",
            [
                add("r1", "p", loop_id="lp", objective="ledger value"),
                complete("r1", result()),
                step("cleanup", age=0),
                advance(CLOCK_GAP),
                add("r2", "p", loop_id="lp", objective="live value"),
                add("r3", "p", loop_id="lp"),
                step("get", task_id="r3"),
            ],
        ),
        carried(
            "stale_waiting_round",
            [
                add("stuck", "p", loop_id="lp", objective="old objective"),
                advance(CLOCK_GAP),
                add("r2", "p", loop_id="lp", objective="new objective"),
                complete("r2", result()),
                step("cleanup", age=0),
                step("get", task_id="stuck"),
                advance(CLOCK_GAP),
                add("r3", "p", loop_id="lp"),
                step("get", task_id="r3"),
            ],
        ),
        carried(
            "other_loops_and_plain_tasks",
            [
                add("r1", "p", loop_id="lp", objective="obj", criteria="crit"),
                complete("r1", result()),
                add("other", "p", loop_id="other-loop"),
                add("plain", "p"),
                add("blank-id", "p", loop_id="   "),
                step("get", task_id="other"),
                step("get", task_id="plain"),
                step("get", task_id="blank-id"),
            ],
        ),
        carried(
            "text_without_a_loop_id",
            [
                add(
                    "plain-1",
                    "p",
                    objective="objective of nothing",
                    criteria="criteria of nothing",
                ),
                add("plain-2", "p"),
                add("blank-id", "p", loop_id="   "),
                step("get", task_id="plain-1"),
                step("get", task_id="plain-2"),
                step("get", task_id="blank-id"),
            ],
        ),
        carried(
            "loop_ids_after_normalisation",
            [
                add("r1", "p", loop_id="lp", objective="obj"),
                add("r2", "p", loop_id="  lp  "),
                step("get", task_id="r2"),
            ],
        ),
        carried(
            "phase_and_label_are_per_round",
            [
                add(
                    "r1",
                    "p",
                    loop_id="lp",
                    objective="obj",
                    phase="build",
                    iteration="iter 1",
                ),
                add("r2", "p", loop_id="lp"),
                step("get", task_id="r2"),
            ],
        ),
        carried(
            "length_limit",
            [
                add("r1", "p", loop_id="lp", objective="o" * (LOOP_TEXT + 100)),
                add("r2", "p", loop_id="lp"),
                step("get", task_id="r2"),
            ],
        ),
        carried(
            "dropped_from_the_ledger",
            [
                add("first", "p", loop_id="loop-0", objective="obj-0"),
                complete("first", result()),
                step("cleanup", age=0),
                *[
                    op
                    for index in range(1, MAX_LOOPS + 1)
                    for op in (
                        add(f"t{index}", "p", loop_id=f"loop-{index}"),
                        complete(f"t{index}", result()),
                        step("cleanup", age=0),
                    )
                ],
                add("again", "p", loop_id="loop-0"),
                step("get", task_id="again"),
            ],
            digest=True,
        ),
        memory(
            "r803_no_queue_slot",
            [
                add("r1", "p", loop_id="lp", objective="obj"),
                add("r2", "p", loop_id="lp"),
                step("get", task_id="r2"),
            ],
            max_tasks=1,
        ),
        carried(
            "clear_all_forgets_the_loop",
            [
                add("r1", "p", loop_id="lp", objective="obj"),
                complete("r1", result()),
                step("clear_all"),
                add("r2", "p", loop_id="lp"),
                step("get", task_id="r2"),
            ],
        ),
    ]
    for index, value in enumerate(omitted):
        scenarios.append(
            carried(
                f"omitted_{index}",
                [
                    add("r1", "p", loop_id="lp", objective="obj", criteria="crit"),
                    add("r2", "p", loop_id="lp", objective=value, criteria=value),
                    step("get", task_id="r2"),
                ],
            )
        )
    return scenarios


def r803_restart() -> list[dict[str, Any]]:
    first = make(
        "r803_restart_values_stored",
        [
            add("r1", "p", loop_id="lp", objective="obj", criteria="crit"),
            add("r2", "p", loop_id="lp"),
            step("restart"),
            step("get", task_id="r2"),
        ],
        max_tasks=50,
    )
    second = make(
        "r803_restart_ledger",
        [
            add("r1", "p", loop_id="lp", objective="obj", criteria="crit"),
            complete("r1", result()),
            step("cleanup", age=0),
            step("restart"),
            step("get", task_id="r1"),
            add("r2", "p", loop_id="lp"),
            step("get", task_id="r2"),
        ],
        max_tasks=50,
    )
    prefix = make(
        "prefix",
        [
            add("r1", "p", loop_id="lp", objective="obj"),
            complete("r1", result()),
            step("cleanup", age=0),
        ],
        max_tasks=50,
    )
    broken = snapshot_after(prefix)
    broken["loop_history"]["lp"]["updated_at"] = "not a timestamp"
    third = make(
        "r803_ledger_without_a_timestamp",
        [
            step("write_file", name="tasks.json", text=json.dumps(broken)),
            step("restart"),
            add("r2", "p", loop_id="lp"),
            step("get", task_id="r2"),
        ],
        max_tasks=50,
    )
    third["steps"] = [*prefix["steps"], *third["steps"]]
    return [first, second, third]


# ---------------------------------------------------------------- p1: loop fields and the ledger


def p1_fields() -> list[dict[str, Any]]:
    legacy = legacy_snapshot(
        {
            "task_id": "t-legacy",
            "prompt": "legacy prompt",
            "predefined_options": None,
            "auto_resubmit_timeout": 240,
        },
        "t-legacy",
    )
    old_ledger = legacy_snapshot({"task_id": "t1", "prompt": "legacy"}, "t1")
    return [
        memory(
            "p1_strip_and_clamp",
            [
                add(
                    "t1",
                    "p",
                    loop_id="  " + "x" * (LOOP_ID + 10) + "  ",
                    objective=" o " + "y" * LOOP_TEXT,
                    phase="  verify  ",
                    criteria="z" * (LOOP_TEXT + 1),
                    iteration="  iter-1  ",
                ),
                step("get", task_id="t1"),
            ],
        ),
        memory(
            "p1_empty_and_not_text",
            [
                add(
                    "t2",
                    "p",
                    loop_id="   ",
                    objective=12345,
                    phase=None,
                    criteria="",
                    iteration=["not", "str"],
                ),
                step("get", task_id="t2"),
            ],
        ),
        memory("p1_omitted", [add("t3", "p"), step("get", task_id="t3")]),
        make(
            "p1_round_trip",
            [
                add(
                    "t1",
                    "p",
                    loop_id="loop-a",
                    objective="objective",
                    phase="implement",
                    criteria="criteria",
                    iteration="iter-2",
                ),
                step("restart"),
                step("get", task_id="t1"),
            ],
        ),
        make(
            "p1_legacy_snapshot_without_loop_keys",
            [step("get", task_id="t-legacy")],
            files={"tasks.json": legacy},
        ),
        make(
            "p1_legacy_snapshot_without_loop_history",
            [step("get", task_id="t1")],
            files={"tasks.json": old_ledger},
        ),
    ]


def p1_ledger() -> list[dict[str, Any]]:
    bounded_rounds = [
        op
        for index in range(MAX_ROUNDS + 5)
        for op in (
            add(f"r{index}", "p", loop_id="lp", iteration=f"iter-{index}"),
            complete(f"r{index}", result(f"verdict-{index}")),
            step("cleanup", age=0),
        )
    ]
    bounded_loops = [
        op
        for index in range(MAX_LOOPS + 3)
        for op in (
            add(f"t{index}", "p", loop_id=f"lp-{index}"),
            complete(f"t{index}", result()),
            step("cleanup", age=0),
        )
    ]
    return [
        memory(
            "p1_ledger_compact_verdict",
            [
                add(
                    "r1",
                    {"repeat": ["p", 5000]},
                    loop_id="lp",
                    objective="obj",
                    phase="verify",
                    criteria="crit",
                    iteration="iter-1",
                    header="Auth",
                ),
                complete("r1", result("v" * (VERDICT + 50), ["approve"], images=3)),
            ],
        ),
        memory(
            "p1_plain_task_records_nothing",
            [add("plain", "p"), complete("plain", result())],
        ),
        memory(
            "p1_double_complete",
            [
                add("r1", "p", loop_id="lp"),
                complete("r1", result("first verdict")),
                complete("r1", result("second verdict")),
            ],
        ),
        memory(
            "p1_ledger_survives_cleanup",
            [
                add("r1", "p", loop_id="lp"),
                complete("r1", result("round 1 verdict")),
                step("cleanup", age=0),
                step("get", task_id="r1"),
            ],
        ),
        memory(
            "p1_last_non_empty_wins",
            [
                add("r1", "p", loop_id="lp", objective="obj-v1"),
                complete("r1", result()),
                add("r2", "p", loop_id="lp", criteria="crit-v2"),
                complete("r2", result()),
            ],
        ),
        memory(
            "p1_live_tasks",
            [add("r1", "p", loop_id="lp", objective="obj", iteration="iter-1")],
        ),
        memory("p1_rounds_bounded", bounded_rounds, max_tasks=200, digest=True),
        memory("p1_loops_bounded", bounded_loops, max_tasks=200, digest=True),
        memory(
            "p1_most_recent_first",
            [
                op
                for index in range(3)
                for op in (
                    add(f"t{index}", "p", loop_id=f"lp-{index}"),
                    complete(f"t{index}", result()),
                )
            ],
            max_tasks=200,
        ),
        make(
            "p1_ledger_across_a_restart",
            [
                add("r1", "p", loop_id="lp"),
                complete("r1", result("verdict-1")),
                step("cleanup", age=0),
                step("restart"),
            ],
        ),
        memory(
            "p1_clear_all_resets_the_ledger",
            [
                add("r1", "p", loop_id="lp"),
                complete("r1", result()),
                step("clear_all"),
            ],
        ),
        memory(
            "p1_loops_endpoint_state",
            [
                add(
                    "lr1",
                    "p",
                    loop_id="api-loop",
                    objective="obj",
                    iteration="iter-1",
                ),
                complete("lr1", result("approve it", ["approve"])),
                step("cleanup", age=0),
                add("lr2", "p", loop_id="api-loop", iteration="iter-2"),
            ],
        ),
    ]


# ---------------------------------------------------------------- r883, countdown_extend: extensions


def r883_model() -> list[dict[str, Any]]:
    def long_task(
        name: str, steps: list[dict[str, Any]], **extra: Any
    ) -> dict[str, Any]:
        return memory(name, [add("t", "p", timeout=300), *steps], **extra)

    refusals = []
    for typing in (None, TYPING):
        refusals.append(
            memory(
                f"r883_other_refusals_typing_{typing}",
                [
                    add("done", "p", timeout=120),
                    complete("done", result()),
                    extend("done", 60, typing=typing),
                    add("off", "p", timeout=0),
                    extend("off", 60, typing=typing),
                    add("low", "p", timeout=120),
                    extend("low", SECONDS_MIN - 1, typing=typing),
                    add("high", "p", timeout=120),
                    extend("high", SECONDS_MAX + 1, typing=typing),
                    step("observe"),
                ],
            )
        )
    return [
        long_task(
            "r883_typing_does_not_draw_on_the_manual_quota",
            [
                *[extend("t", 60) for _ in range(MAX_EXTENDS)],
                extend("t", 60),
                extend("t", 60, typing=TYPING),
            ],
        ),
        long_task(
            "r883_the_counters_do_not_use_each_other_up",
            [
                *[extend("t", 60, typing=TYPING) for _ in range(TYPING)],
                extend("t", 60, typing=TYPING),
                *[extend("t", 60) for _ in range(MAX_EXTENDS)],
                extend("t", 60),
            ],
            digest=True,
        ),
        long_task(
            "r883_a_refused_typing_extension_changes_nothing",
            [
                *[extend("t", 60, typing=TYPING) for _ in range(TYPING)],
                step("observe"),
                extend("t", 60, typing=TYPING),
                step("observe"),
            ],
            digest=True,
        ),
        *refusals,
        long_task("r883_without_the_typing_cap_it_is_manual", [extend("t", 60)]),
        make(
            "r883_the_counters_stay_in_memory",
            [
                add("t", "p", timeout=300),
                extend("t", 60),
                extend("t", 60, typing=TYPING),
                step("restart"),
                step("get", task_id="t"),
            ],
        ),
    ]


def extend_model() -> list[dict[str, Any]]:
    return [
        memory(
            "extend_increases_timeout_and_used",
            [
                add("t1", "hello", timeout=120),
                step("get", task_id="t1"),
                extend("t1", 60),
                step("get", task_id="t1"),
            ],
        ),
        memory(
            "extend_respects_the_maximum",
            [
                add("t1", "hi", timeout=120),
                extend("t1", 60),
                extend("t1", 60),
                extend("t1", 60),
                extend("t1", 60),
                step("get", task_id="t1"),
            ],
        ),
        memory(
            "extend_refuses_a_completed_task",
            [
                add("t1", "hi", timeout=120),
                complete("t1", result()),
                extend("t1", 60),
            ],
        ),
        memory(
            "extend_refuses_a_task_without_auto_resubmit",
            [add("t1", "hi", timeout=0), extend("t1", 60)],
        ),
        memory(
            "extend_refuses_seconds_out_of_range",
            [
                add("t1", "hi", timeout=120),
                extend("t1", 5),
                extend("t1", 301),
                extend("t1", 0),
                extend("t1", -10),
                step("get", task_id="t1"),
            ],
        ),
        memory(
            "extend_remaining_time_grows",
            [
                add("t1", "hi", timeout=120),
                step("get", task_id="t1"),
                extend("t1", 60),
                step("get", task_id="t1"),
            ],
        ),
        memory(
            "extend_unknown_task",
            [extend("nothing", 60), extend("nothing", 60, typing=TYPING)],
        ),
    ]


# ---------------------------------------------------------------- mining3, r702: task fields


def header_label() -> list[dict[str, Any]]:
    return [
        memory(
            "mining3_header_label",
            [
                add("t-short", "p", header="Auth"),
                add("t-16", "p", header="x" * 16),
                add("t-17", "p", header="x" * 17),
                add("t-empty", "p", header=""),
                add("t-ws", "p", header="   "),
                add("t-none", "p"),
                add("t-25", "p", header="x" * 25),
                add("t-padded", "p", header="  " + "y" * 20 + "  "),
                *[
                    step("get", task_id=name)
                    for name in (
                        "t-short",
                        "t-16",
                        "t-17",
                        "t-empty",
                        "t-ws",
                        "t-none",
                        "t-25",
                        "t-padded",
                    )
                ],
            ],
        ),
        make(
            "mining3_header_label_restart",
            [
                add("t-persist", "p", header="DB"),
                step("restart"),
                step("get", task_id="t-persist"),
            ],
        ),
    ]


def explicit_timeout() -> list[dict[str, Any]]:
    return [
        memory(
            "r702_explicit_task_keeps_its_timeout",
            [
                add("explicit-1", "p", timeout=3600, explicit=True),
                step("update_timeout_all", seconds=30),
                step("get", task_id="explicit-1"),
            ],
        ),
        memory(
            "r702_implicit_task_follows_the_config",
            [
                add("implicit-1", "p", timeout=240),
                step("update_timeout_all", seconds=30),
                step("get", task_id="implicit-1"),
            ],
        ),
        memory(
            "r702_only_the_implicit_task_is_updated",
            [
                add("e", "p", timeout=3600, explicit=True),
                add("i", "p", timeout=240),
                step("update_timeout_all", seconds=60),
                step("get", task_id="e"),
                step("get", task_id="i"),
            ],
        ),
        memory(
            "r702_the_flag_defaults_to_false",
            [add("legacy", "p", timeout=240), step("get", task_id="legacy")],
        ),
        make(
            "r702_the_flag_survives_a_restart",
            [
                add("e", "p", timeout=3600, explicit=True),
                add("i", "p", timeout=240),
                step("restart"),
                step("get", task_id="e"),
                step("get", task_id="i"),
                step("update_timeout_all", seconds=60),
                step("get", task_id="e"),
                step("get", task_id="i"),
            ],
        ),
    ]


def constants() -> dict[str, Any]:
    probe_wait = 15 - 1 + runtime_constants.BACKEND_BUFFER
    assert sf._DEADLINE_EXTENSION_PROBE_MAX * probe_wait > TYPING * 60
    return {
        "COUNTDOWN_EXTENDS_MAX": MAX_EXTENDS,
        "COUNTDOWN_EXTEND_DEFAULT_SECONDS": task_routes.COUNTDOWN_EXTEND_DEFAULT_SECONDS,
        "COUNTDOWN_EXTEND_SECONDS_MIN": SECONDS_MIN,
        "COUNTDOWN_EXTEND_SECONDS_MAX": SECONDS_MAX,
        "COUNTDOWN_TYPING_EXTENDS_MAX": TYPING,
        "COUNTDOWN_EXTEND_REASONS": list(task_routes.COUNTDOWN_EXTEND_REASONS),
        "HEADER_LABEL_MAX_LENGTH": task_constants.HEADER_LABEL_MAX_LENGTH,
        "LOOP_ID_MAX_LENGTH": LOOP_ID,
        "LOOP_TEXT_MAX_LENGTH": LOOP_TEXT,
        "LOOP_LABEL_MAX_LENGTH": task_constants.LOOP_LABEL_MAX_LENGTH,
        "LOOP_HISTORY_MAX_LOOPS": MAX_LOOPS,
        "LOOP_HISTORY_MAX_ROUNDS": MAX_ROUNDS,
        "LOOP_VERDICT_MAX_LENGTH": VERDICT,
        "PLACEHOLDER_MAX_LENGTH": task_constants.PLACEHOLDER_MAX_LENGTH,
        "BACKEND_BUFFER": runtime_constants.BACKEND_BUFFER,
        "DEADLINE_EXTENSION_PROBE_MAX": sf._DEADLINE_EXTENSION_PROBE_MAX,
    }


def scenarios() -> list[dict[str, Any]]:
    return [
        *r803_in_memory(),
        *r803_restart(),
        *p1_fields(),
        *p1_ledger(),
        *r883_model(),
        *extend_model(),
        *header_label(),
        *explicit_timeout(),
    ]


def main() -> None:
    data = {
        "python": sys.version.split()[0],
        "constants": constants(),
        "scenarios": record(scenarios()),
    }
    write_vectors("tasks_gap_queue", data)


if __name__ == "__main__":
    main()
