"""The server info lists the newest log lines of both processes, oldest first.

The Web UI sends its lines as JSON. A line with no time, or a time that is not a
finite number, must not stop the other lines from showing.
"""

from __future__ import annotations

import unittest
from types import SimpleNamespace
from typing import Any
from unittest.mock import patch

from ai_intervention_agent import server


def _info_with_web_ui_entries(entries: list[Any]) -> dict[str, Any]:
    closed_port = SimpleNamespace(host="127.0.0.1", port=9)
    with (
        patch.object(server, "get_web_ui_config", return_value=(closed_port, 240)),
        patch.object(server, "_web_ui_up", return_value=True),
        patch.object(server, "_fetch_sse_stats_cached", return_value={}),
        patch.object(server, "_web_ui_task_counts", return_value={}),
        patch.object(
            server, "_fetch_recent_logs_cached", return_value={"entries": entries}
        ),
        patch(
            "ai_intervention_agent.enhanced_logging.get_recent_logs",
            return_value=[{"ts_unix": 100, "message": "own process"}],
        ),
    ):
        return server.server_info_resource()


class TestServerInfoSortsLogsWithABadTime(unittest.TestCase):
    def test_lines_with_good_times_come_oldest_first(self) -> None:
        info = _info_with_web_ui_entries(
            [
                {"ts_unix": 300.5, "message": "late"},
                {"ts_unix": 50, "message": "early"},
            ]
        )
        logs = info["recent_logs"]
        self.assertNotIn("error", logs)
        self.assertEqual(
            [entry["message"] for entry in logs["entries"]],
            ["early", "own process", "late"],
        )

    def test_a_bad_time_sorts_first_and_costs_no_other_line(self) -> None:
        info = _info_with_web_ui_entries(
            [
                {"ts_unix": 200, "message": "good"},
                {"ts_unix": None, "message": "none"},
                {"ts_unix": "12", "message": "text"},
                {"message": "missing"},
                {"ts_unix": float("nan"), "message": "nan"},
                {"ts_unix": float("inf"), "message": "inf"},
                {"ts_unix": True, "message": "bool"},
            ]
        )
        logs = info["recent_logs"]
        self.assertNotIn("error", logs)
        self.assertEqual(
            [entry["message"] for entry in logs["entries"]],
            ["none", "text", "missing", "nan", "inf", "bool", "own process", "good"],
        )
        self.assertEqual(logs["count"], 8)


if __name__ == "__main__":
    unittest.main()
