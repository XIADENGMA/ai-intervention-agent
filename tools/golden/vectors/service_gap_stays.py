"""Record what `_others_still_use_web_ui` says of the answers that a test feeds it.

`test_web_ui_stays_while_in_use.py` calls it on 14 answers of the Web UI to the release of a lease
(`TestWhatTheAnswerSays`), and `TestCleanupAllWithTheLease` feeds `cleanup_all` five more with a
count that makes no sense. The answers are copied here, so the recorded cases are a superset of
the test cases. The older recorder `service_client` has most of them, but not `{"leases": "2"}`,
`{"leases": 2.0}` and the answer with `"exiting": true` and one lease left.

Each case is an answer and the verdict. Python asks `isinstance(leases, int)` and then rejects a
bool, so a float, a numeric text and a bool are all "no lease left".
"""

from __future__ import annotations

from typing import Any

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import service_manager as sm  # noqa: E402


def answer(leases: int, *, exiting: bool = False) -> dict[str, Any]:
    """`_answer` of the test file."""
    return {"status": "ok", "leases": leases, "exiting": exiting}


# `TestWhatTheAnswerSays.test_a_lease_that_is_left_means_others_use_the_web_ui`
LEFT: list[Any] = [
    answer(1),
    answer(3),
    {"leases": 2},
    {"leases": 1, "exiting": True},
]

# `TestWhatTheAnswerSays.test_anything_else_does_not`
NOT_LEFT: list[Any] = [
    answer(0),
    answer(0, exiting=True),
    {"leases": -1},
    {"leases": True},
    {"leases": False},
    {"leases": "2"},
    {"leases": 2.0},
    {"leases": None},
    {},
    None,
]

# `TestCleanupAllWithTheLease.test_an_answer_that_makes_no_sense_does_not_keep_the_web_ui`
NO_SENSE: list[Any] = [{"leases": leases} for leases in (True, "2", -1, None, 2.5)]

# Neighbours: other types in the place of the count, other shapes of the answer, big numbers.
MORE: list[Any] = [
    {"leases": 0},
    {"leases": 1},
    {"leases": 1_000_000},
    {"leases": 9_223_372_036_854_775_807},
    {"leases": 1.0},
    {"leases": 0.0},
    {"leases": -0.0},
    {"leases": "1"},
    {"leases": "0"},
    {"leases": ""},
    {"leases": []},
    {"leases": [1]},
    {"leases": {"n": 1}},
    {"lease": 3},
    {"Leases": 3},
    {"status": "ok"},
    {"status": "ok", "leases": 2},
    {"status": "error", "leases": 2},
    {"leases": 2, "exiting": True, "extra": [1, 2, 3]},
    [],
    [1],
    [{"leases": 2}],
    "leases",
    "",
    0,
    5,
    1.5,
    True,
    False,
]


def main() -> None:
    cases: list[dict[str, Any]] = []
    for item in [*LEFT, *NOT_LEFT, *NO_SENSE, *MORE]:
        cases.append({"in": item, "out": sm._others_still_use_web_ui(item)})
    write_vectors("service_gap_stays", {"answers": cases})


if __name__ == "__main__":
    main()
