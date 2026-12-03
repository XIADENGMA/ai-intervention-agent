"""Record the recent-logs route and the limit of `get_recent_logs` with the values of r52b.

`tests/test_recent_logs_endpoint_r52b.py` reads the source of the route for its path, its method,
its limit and its call of `get_recent_logs`, and calls `get_recent_logs(limit=N)` on a ring that
holds 150 lines (`msg-0` to `msg-149`, level WARNING, logger `src`). This recorder runs the helper
with the limits of the test and the real route on the same ring, so that a Rust test can name each
Python test and check the visible behavior behind the source checks.

- `helper`: `get_recent_logs(limit=N)` for the limits of the test. A row has the `limit`, the
  `count`, the `messages` and the first entry without its time (`first`, whose keys are listed
  in `keys`, time included).
- `routes`: calls of `GET /api/system/recent-logs` on the same ring. A row has the `method`, the
  `peer` address, the `query` and, for an answer with entries, `status`, `count`, the first and
  the last message, `keys` of the body and the fields of the first entry. A refused method keeps
  its `status`, its `allow` header and its `body`.

The limit of the route is read with `str.strip()` and `int()`, and only 1 to 200 counts. Every other
text gives the default of 50, and the rows hold the texts that tell a copy from a guess: spaces,
underscores, a sign, a full-width digit, a decimal point, a number that is too big, and a second
`limit`. Those rows are not in the Python test.
"""

from __future__ import annotations

import logging
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import enhanced_logging as el  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402

PATH = "/api/system/recent-logs"
LOOPBACK = "127.0.0.1"
NETWORK = "192.168.1.5"
LINES = 150

HELPER_LIMITS: list[tuple[str, int | str]] = [
    ("TestGetRecentLogsAPISupportsLimit.test_limit_50_returns_50", 50),
    (
        "TestGetRecentLogsAPISupportsLimit.test_limit_at_buffer_max_returns_all_entries",
        "maxlen",
    ),
    (
        "TestGetRecentLogsAPISupportsLimit.test_limit_greater_than_buffer_returns_all_entries",
        999,
    ),
]

# test or reason, method, peer, query
Call = tuple[str, str, str, str]
ROUTES: list[Call] = [
    ("the route is registered, and its handler reads the ring", "GET", LOOPBACK, ""),
    ("no loopback gate: a visitor from the network may read", "GET", NETWORK, ""),
    ("the default limit", "GET", LOOPBACK, "?limit=50"),
    ("the whole ring", "GET", LOOPBACK, "?limit=200"),
    (
        "a limit above the ring size is the default, not 200",
        "GET",
        LOOPBACK,
        "?limit=999",
    ),
    ("not in the Python test", "GET", LOOPBACK, "?limit=201"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=1"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=7"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=0"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=-5"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=abc"),
    ("not in the Python test", "GET", LOOPBACK, "?limit="),
    ("not in the Python test", "GET", LOOPBACK, "?limit=%2025%20"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=2.5"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=1_0"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=_10"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=%2B7"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=0x10"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=%EF%BC%95"),
    ("not in the Python test", "GET", LOOPBACK, "?limit=10&limit=20"),
    ("not in the Python test", "GET", LOOPBACK, "?other=1&limit=3"),
    ("not in the Python test", "GET", NETWORK, "?limit=3"),
    ("the route accepts GET only", "POST", LOOPBACK, ""),
    ("the route accepts GET only", "PUT", LOOPBACK, ""),
    ("the route accepts GET only", "DELETE", LOOPBACK, ""),
]


def fill_ring() -> None:
    el.clear_recent_logs()
    for i in range(LINES):
        el._record_to_ring(logging.WARNING, "src", f"msg-{i}")


def without_time(entry: dict[str, Any]) -> dict[str, Any]:
    """The time is the clock of the machine, so it is not part of the vector."""
    return {key: value for key, value in entry.items() if key != "ts_unix"}


def helper_rows() -> list[dict[str, Any]]:
    out = []
    for test, limit in HELPER_LIMITS:
        fill_ring()
        number: Any = el._LOG_RING_MAXLEN if limit == "maxlen" else limit
        entries = el.get_recent_logs(limit=number)
        out.append(
            {
                "test": test,
                "limit": number,
                "count": len(entries),
                "messages": [entry["message"] for entry in entries],
                "keys": sorted(entries[0]),
                "first": without_time(entries[0]),
                "time_is_int": all(
                    isinstance(entry["ts_unix"], int) for entry in entries
                ),
            }
        )
    el.clear_recent_logs()
    return out


def route_rows() -> list[dict[str, Any]]:
    ui = WebFeedbackUI(prompt="recent logs", task_id="recent-logs", port=0)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    out = []
    for why, method, peer, query in ROUTES:
        fill_ring()
        response = ui.app.test_client().open(
            PATH + query, method=method, environ_overrides={"REMOTE_ADDR": peer}
        )
        row: dict[str, Any] = {
            "why": why,
            "method": method,
            "peer": peer,
            "query": query,
            "status": response.status_code,
        }
        body: Any = response.get_json(silent=True)
        if response.status_code == 200:
            entries = body["entries"]
            row["count"] = body["count"]
            row["entries_match_count"] = len(entries) == body["count"]
            row["first"] = entries[0]["message"] if entries else None
            row["last"] = entries[-1]["message"] if entries else None
            row["keys"] = sorted(body)
            row["entry"] = without_time(entries[0]) if entries else None
            row["success"] = body["success"]
        else:
            row["allow"] = response.headers.get("Allow")
            row["body"] = body
        out.append(row)
    el.clear_recent_logs()
    return out


def main() -> None:
    data = {
        "lines": LINES,
        "ring_maxlen": el._LOG_RING_MAXLEN,
        "default_limit": 50,
        "helper": helper_rows(),
        "routes": route_rows(),
    }
    write_vectors("gap_system_recent_logs", data)
    print(f"{len(data['helper'])} helper rows, {len(data['routes'])} route rows")


if __name__ == "__main__":
    main()
