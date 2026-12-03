"""Record the literal stamps of r208 for `_compute_age_seconds_from_iso`.

The tests of r208 build their stamps from the wall clock (`datetime.now(UTC) - timedelta(...)`) and
accept a range of ages, because the clock moves while the test runs. This recorder holds the clock
of the module still at one instant and writes the same stamps out as text, so that the age is one
exact number that Rust must give too. The stamps that cannot be built from a range are the
malformed ones and the empty one, which are written as in the tests.

The clock stands at 2023-11-14 22:13:20.5 UTC (1700000000.5). A case is a text and the age that
Python gave, or `null`.
"""

from __future__ import annotations

from datetime import UTC, datetime, timedelta
from typing import Any
from unittest import mock

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402

NOW_UNIX = 1_700_000_000.5
NOW = datetime.fromtimestamp(NOW_UNIX, UTC)


class Frozen(datetime):
    """The `datetime` of the module, with a `now` that does not move."""

    @classmethod
    def now(cls, tz: Any = None) -> Any:
        return NOW if tz is None else NOW.astimezone(tz)


def ago(seconds: float = 0, days: float = 0) -> str:
    stamp = NOW - timedelta(seconds=seconds, days=days)
    return stamp.isoformat().replace("+00:00", "Z")


def ahead(seconds: float = 0, days: float = 0) -> str:
    stamp = NOW + timedelta(seconds=seconds, days=days)
    return stamp.isoformat().replace("+00:00", "Z")


# The stamps of the tests first, in the order of the file, then a few that the tests leave out.
STAMPS: list[str] = [
    "",
    "not_a_date",
    "2026-13-01",
    "2026-XX-15T00:00:00Z",
    ago(seconds=30),
    (NOW - timedelta(seconds=60)).isoformat(),
    ago(days=45),
    ago(seconds=0),
    ago(seconds=10),
    # `test_fractional_seconds_in_timestamp_still_returns_int`: ten and a half seconds back, with
    # microseconds in the text.
    "2023-11-14T22:13:09.876543Z",
    ahead(seconds=10),
    ahead(days=1),
    # Outside the tests.
    "2023-11-14T22:13:10",
    "2023-11-14",
    "2023-11-14T22:13:20.900000Z",
    "2023-11-14T22:13:21Z",
    "2023-11-14T22:13:22Z",
    "2023-11-14T22:13:10+05:30",
    "2023-11-14T22:13:10-08:00",
    "2023-11-14T22:13:10z",
    " 2023-11-14T22:13:10Z",
]


def main() -> None:
    cases: list[dict[str, Any]] = []
    with mock.patch.object(S, "datetime", Frozen):
        for text in STAMPS:
            cases.append({"in": text, "out": S._compute_age_seconds_from_iso(text)})
    write_vectors("gap_system_age", {"now": NOW_UNIX, "cases": cases})


if __name__ == "__main__":
    main()
