"""Record the queue scripts of the tests for the first answer and for the places in the queue.

`tests/test_first_answer_wins_r851.py` asks of `TaskQueue.complete_task` that the first answer of
a task stays and that a later one changes nothing: not the result, not the time, not the events,
not the file and not the ledger of a loop. `tests/test_answered_tasks_take_no_place_r1009.py`
asks that an answered task frees its place at once and still waits to be fetched.

Each scenario replays the calls of one test case on the Python `TaskQueue` with the values that
the test uses, and `_tasks_harness` records what a caller can see after every call. A test that
sets a timestamp by hand lets time pass on the fake clock instead. The test that counts calls of
`_persist` writes a file of its own into the data directory after the first answer, so a later
write would show as a changed file.

`crates/ai-intervention-agent/tests/rest1_queue.rs` plays the same scripts on the Rust queue.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _tasks_harness import record
from _tasks_script import add, advance, complete, scenario, step
from _util import write_vectors

FIRST = {"user_input": "first", "selected_options": ["a"]}
SECOND = {"user_input": "second", "selected_options": ["b"]}

#: The text that stands in for the snapshot. A write after it would replace or remove it.
SENTINEL = "left alone"

#: `CAPACITY` of the test of r1009.
CAPACITY = 3


def observe() -> dict[str, Any]:
    return step("observe")


def get(task_id: str) -> dict[str, Any]:
    return step("get", task_id=task_id)


def held(name: str, steps: list[dict[str, Any]], **extra: Any) -> dict[str, Any]:
    """The `queue` fixture of r851: ten places, no file, and the task `t1` waiting for an answer."""
    return scenario(
        f"r851_{name}",
        [add("t1", "prompt", timeout=0), *steps],
        persist="none",
        **extra,
    )


def first_answer_wins() -> list[dict[str, Any]]:
    return [
        held(
            "the_first_answer_is_taken_and_a_later_one_is_not",
            [complete("t1", FIRST), complete("t1", SECOND), complete("t1", SECOND)],
        ),
        held(
            "what_stays_is_the_first_answer_with_its_own_timestamp",
            [complete("t1", FIRST), advance(5), complete("t1", SECOND), get("t1")],
        ),
        scenario(
            "r851_a_refused_answer_sends_no_event_and_writes_nothing",
            [
                add("t1", "prompt", timeout=0),
                complete("t1", FIRST),
                step("write_file", name="tasks.json", text=SENTINEL),
                complete("t1", SECOND),
            ],
        ),
        held(
            "the_retention_timer_is_not_started_over",
            [
                complete("t1", FIRST),
                advance(30),
                complete("t1", SECOND),
                step("cleanup", age=10),
                get("t1"),
            ],
        ),
        held(
            "a_refused_answer_is_not_a_second_round_of_the_loop",
            [
                add("r1", "prompt", loop_id="lp", timeout=0),
                complete("r1", FIRST),
                complete("r1", SECOND),
            ],
        ),
        held(
            "the_task_that_follows_is_not_disturbed",
            [
                add("t2", "second prompt", timeout=0),
                complete("t1", FIRST),
                get("t2"),
                complete("t1", SECOND),
                get("t2"),
            ],
        ),
        held(
            "each_task_has_its_own_first_answer",
            [
                add("t2", "second prompt", timeout=0),
                complete("t1", FIRST),
                complete("t2", SECOND),
                get("t1"),
                get("t2"),
            ],
        ),
        held(
            "a_task_that_is_not_there_is_refused_as_before", [complete("nope", FIRST)]
        ),
        # The tests use the active task. A task that still waits has one answer as well.
        held(
            "a_task_that_waits_has_one_answer_too",
            [
                add("t2", "second prompt", timeout=0),
                complete("t2", FIRST),
                complete("t2", SECOND),
                get("t2"),
            ],
        ),
    ]


def fill(*names: str) -> list[dict[str, Any]]:
    """`fill` of the test of r1009: one unanswered task for each name."""
    return [add(name, f"question {name}", timeout=600) for name in names]


def places(name: str, steps: list[dict[str, Any]], **extra: Any) -> dict[str, Any]:
    return scenario(f"r1009_{name}", steps, max_tasks=CAPACITY, **extra)


def answered_tasks_take_no_place() -> list[dict[str, Any]]:
    answer = {"user_input": "yes"}
    return [
        places(
            "a_queue_of_unanswered_tasks_refuses_one_more",
            [*fill("a", "b", "c"), add("d", "question d"), get("d")],
            persist="none",
        ),
        places(
            "an_answer_frees_its_place_at_once",
            [
                *fill("a", "b", "c"),
                complete("a", answer),
                add("d", "question d"),
                add("e", "question e"),
            ],
            persist="none",
        ),
        places(
            "the_answered_task_is_still_there_to_fetch",
            [*fill("a", "b", "c"), complete("a", answer), *fill("d"), get("a")],
            persist="none",
        ),
        places(
            "an_answered_id_stays_taken_until_the_cleanup",
            [
                *fill("a"),
                complete("a", answer),
                add("a", "again"),
                step("cleanup", age=-1),
                add("a", "again"),
            ],
            persist="none",
        ),
        places(
            "the_counts_can_hold_more_than_max_while_answers_wait",
            [*fill("a", "b", "c"), complete("a", answer), *fill("d"), observe()],
            persist="none",
        ),
        places(
            "a_restart_brings_back_the_unanswered_tasks_only",
            [
                *fill("a", "b", "c"),
                complete("a", answer),
                *fill("d"),
                step("restart"),
                add("e", "question e"),
                observe(),
            ],
        ),
    ]


def scenarios() -> list[dict[str, Any]]:
    return [*first_answer_wins(), *answered_tasks_take_no_place()]


def main() -> None:
    data = {
        "python": sys.version.split()[0],
        "scenarios": record(scenarios()),
    }
    write_vectors("rest1_queue", data)


if __name__ == "__main__":
    main()
