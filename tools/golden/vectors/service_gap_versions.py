"""Record the version rules that `test_an_older_web_ui_that_nobody_uses_is_replaced.py` tests.

The tests call `_release_numbers` and `_is_older_than_this_process` with fixed lists of texts,
against a process that runs `1.10.0`, and against four processes that do not know their release.
The lists are copied here, so the recorded cases are a superset of the test cases. The cases that
the older recorder `service_version` made come from its own generator and miss several of these
texts (`1.9.99`, `1.10.0.dev3`, `1.10.1`, `2026.11.23`).

Three sets. `release`: the release part of a text, or null. `older`: whether `theirs` is older
than a process that runs `ours`. `order`: how two releases compare as tuples of numbers.
"""

from __future__ import annotations

from typing import Any
from unittest import mock

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import service_manager as sm  # noqa: E402

OWN = "1.10.0"
OLD = "1.9.1"

# `TestReleaseNumbers.test_the_release_part_without_trailing_zeros`
RELEASE_TEXTS: list[str] = [
    "1.9.1",
    "1.10.0",
    "1.10",
    "2",
    "2.0.0",
    "v2.1",
    "  1.9.1  ",
    "1.9.1rc1",
    "1.9.1.dev0",
    "1.9.1+local",
    "1.9.1-beta.2",
    "2026.11.23",
    "0.0.0",
]

# `TestReleaseNumbers.test_what_is_no_release`
NO_RELEASE: list[Any] = [
    None,
    12,
    1.5,
    ["1.9.1"],
    {"version": "1.9.1"},
    "",
    "  ",
    "unknown",
    "main",
    "-1.0",
    ".5",
]

# `TestWhichReleasesAreOlder.test_against_a_process_that_runs_1_10_0`
THEIRS: list[Any] = [
    "1.9.1",
    "1.9.99",
    "1.9",
    "0.9.0",
    "1.9.1rc1",
    "1.10.0",
    "1.10",
    "1.10.0rc1",
    "1.10.0.dev3",
    "1.10.1",
    "1.11.0",
    "2.0.0",
    "",
    "unknown",
    "0.0.0+local",
    "main",
    None,
    12,
    ["1.9.1"],
]

# `TestWhichReleasesAreOlder.test_a_process_that_does_not_know_its_release_replaces_nothing`
UNKNOWN_OURS = ["", "unknown", "0.0.0+local", "main"]

# What the other tests of the file make a Web UI report.
MORE_THEIRS: list[Any] = [
    "0.0.1",
    OLD,
    OWN,
    "1.9.2",
    "99.0.0",
    "1.10.0.0",
    "v1.9.1",
    " 1.9.1 ",
    "01.09.01",
    True,
    {"v": "1.9.1"},
]

# `TestReleaseNumbers.test_numbers_are_compared_as_numbers_not_as_text`, and its neighbours.
ORDER_PAIRS = [
    ("1.9.1", "1.10.0"),
    ("1.10.0", "1.9.1"),
    ("1.9", "1.9.1"),
    ("1.9.1", "1.9"),
    ("1.9.1", "1.9.1.0"),
    ("1.9.1.0", "1.9.1"),
    ("2", "1.99.99"),
    ("1.99.99", "2"),
    ("2026.11.23", "2026.11.3"),
    ("2026.11.3", "2026.11.23"),
    ("0.0.0", "0.0.1"),
    ("1", "1.0.0"),
]


def numbers(text: Any) -> Any:
    found = sm._release_numbers(text)
    return None if found is None else list(found)


def older(ours: str, theirs: Any) -> bool:
    with mock.patch.object(sm, "_own_version", lambda: ours):
        return sm._is_older_than_this_process(theirs)


def main() -> None:
    release = [{"in": text, "out": numbers(text)} for text in RELEASE_TEXTS]
    release += [{"in": value, "out": numbers(value)} for value in NO_RELEASE]

    cases = []
    for ours in (OWN, "1.9.2"):
        for theirs in [*THEIRS, *MORE_THEIRS]:
            cases.append({"ours": ours, "theirs": theirs, "out": older(ours, theirs)})
    for ours in UNKNOWN_OURS:
        for theirs in ["0.0.1", OLD, OWN, "", None, 12]:
            cases.append({"ours": ours, "theirs": theirs, "out": older(ours, theirs)})

    order = []
    for left, right in ORDER_PAIRS:
        a, b = sm._release_numbers(left), sm._release_numbers(right)
        assert a is not None and b is not None
        order.append({"left": left, "right": right, "less": a < b})

    write_vectors(
        "service_gap_versions", {"release": release, "older": cases, "order": order}
    )


if __name__ == "__main__":
    main()
