"""The countdown of a task tab stops at 0.

While the reviewer types, the page holds a countdown at 0. A task that has no deadline counted
on to -1, -2, ... and showed that in the ring and its tooltip; the path with a deadline
stopped at 0 already.
"""

from __future__ import annotations

import json
import textwrap
import unittest

from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    MULTI_TASK_JS,
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function


def _run(case_js: str) -> dict:
    function = _extract_function(
        MULTI_TASK_JS.read_text(encoding="utf-8"), "calculateTaskCountdownRemaining"
    )
    script = (
        textwrap.dedent(
            """
            const window = { taskDeadlines: {}, serverTimeOffset: 0 };
            """
        )
        + function
        + "\n"
        + case_js
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheCountdownStopsAtZero(unittest.TestCase):
    def test_a_task_without_a_deadline_holds_at_zero(self) -> None:
        got = _run(
            """
            const entry = { remaining: 2 };
            const seen = [];
            for (let i = 0; i < 4; i += 1) {
              entry.remaining = calculateTaskCountdownRemaining('t', entry);
              seen.push(entry.remaining);
            }
            process.stdout.write(JSON.stringify({ seen }));
            """
        )
        self.assertEqual(got["seen"], [1, 0, 0, 0])

    def test_a_deadline_in_the_past_gives_zero(self) -> None:
        got = _run(
            """
            window.taskDeadlines.t = Date.now() / 1000 - 30;
            process.stdout.write(JSON.stringify({
              value: calculateTaskCountdownRemaining('t', { remaining: 5 }),
            }));
            """
        )
        self.assertEqual(got["value"], 0)

    def test_a_deadline_in_the_future_gives_the_seconds_left(self) -> None:
        got = _run(
            """
            window.taskDeadlines.t = Date.now() / 1000 + 90;
            process.stdout.write(JSON.stringify({
              value: calculateTaskCountdownRemaining('t', { remaining: 5 }),
            }));
            """
        )
        self.assertIn(got["value"], (89, 90))


if __name__ == "__main__":
    unittest.main()
