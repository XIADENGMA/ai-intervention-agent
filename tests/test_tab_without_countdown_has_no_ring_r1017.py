r"""Task tabs skip the countdown ring when ``auto_resubmit_timeout <= 0``.

Matches the VS Code panel: only active countdowns get a ring. Node vm tests call real
``createTaskTab()`` for off, default, null timeout, running, and completed tasks.
"""

from __future__ import annotations

import json
import re
import shutil
from pathlib import Path
from typing import Any

import pytest

from tests.test_multi_task_poll_controller_lifecycle_r452 import _poll_harness
from tests.test_settings_manager_language_change_r452 import _run_node

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

# The page's rings, as the tab holds them.  ``AIIA_I18N.t`` answers with the key and the
# parameters, so the tooltip shows which sentence was asked for and which number went into it.
PRELUDE = r"""
window.AIIA_I18N = {
  t: (key, params) => (params ? key + ':' + JSON.stringify(params) : key),
};
function ringsOf(task) {
  const tab = createTaskTab(task);
  return tab.children
    .filter((child) => child.className === 'countdown-ring')
    .map((ring) => ({
      id: ring.id,
      title: ring.title,
      number: (/<span class="countdown-number">([^<]*)<\/span>/.exec(ring.innerHTML) || [])[1],
    }));
}
"""


def _rings(task: dict[str, Any], *, live_countdown: dict[str, Any] | None = None):
    """Rings that ``createTaskTab(task)`` puts on the tab (``live_countdown``: an entry of
    ``taskCountdowns`` for the task, i.e. a countdown that is already running)."""
    setup = (
        f"taskCountdowns[{task['task_id']!r}] = {json.dumps(live_countdown)};"
        if live_countdown is not None
        else ""
    )
    case = f"""
        {setup}
        process.stdout.write(JSON.stringify(ringsOf({json.dumps(task)})));
    """
    rings: list[dict[str, Any]] = json.loads(_run_node(_poll_harness(PRELUDE + case)))
    return rings


# ---------------------------------------------------------------------------
# a countdown that is switched off draws nothing
# ---------------------------------------------------------------------------

OFF_TASKS = [
    pytest.param(
        {
            "task_id": "off-aaa-001",
            "status": "active",
            "auto_resubmit_timeout": 0,
            "remaining_time": 0,
        },
        id="active-remaining-0",
    ),
    pytest.param(
        {"task_id": "off-bbb-002", "status": "pending", "auto_resubmit_timeout": 0},
        id="pending",
    ),
    pytest.param(
        {
            "task_id": "off-ccc-003",
            "status": "pending",
            "auto_resubmit_timeout": 0,
            "remaining_time": 0,
        },
        id="pending-remaining-0",
    ),
    pytest.param(
        {"task_id": "off-ddd-004", "status": "active", "auto_resubmit_timeout": -1},
        id="negative-is-off-too",
    ),
]


class TestACountdownThatIsOffDrawsNoRing:
    @pytest.mark.parametrize("task", OFF_TASKS)
    def test_the_tab_has_no_ring(self, task: dict[str, Any]) -> None:
        assert _rings(task) == []

    def test_the_tab_still_has_its_name_and_its_state(self) -> None:
        # the ring is the only thing that goes: the label, the tooltip and the aria state stay
        out = json.loads(
            _run_node(
                _poll_harness(
                    PRELUDE
                    + r"""
                    const tab = createTaskTab({
                      task_id: 'off-eee-005', status: 'active', auto_resubmit_timeout: 0,
                    });
                    const text = tab.children.find((c) => c.className === 'task-tab-text');
                    process.stdout.write(JSON.stringify({
                      children: tab.children.map((c) => c.className),
                      text: text && text.textContent,
                      title: text && text.title,
                      aria: tab.attributes['aria-selected'],
                      taskId: tab.dataset.taskId,
                    }));
                    """
                )
            )
        )
        assert out == {
            "children": ["task-tab-text"],
            "text": "off-eee 005",
            "title": "off-eee-005\npage.taskTabCopyHint",
            "aria": "true",
            "taskId": "off-eee-005",
        }

    def test_a_list_of_mixed_tasks_gets_a_ring_only_where_a_countdown_runs(
        self,
    ) -> None:
        out = json.loads(
            _run_node(
                _poll_harness(
                    PRELUDE
                    + r"""
                    const tasks = [
                      { task_id: 'mix-aaa-001', status: 'active', auto_resubmit_timeout: 240, remaining_time: 90 },
                      { task_id: 'mix-bbb-002', status: 'pending', auto_resubmit_timeout: 0 },
                      { task_id: 'mix-ccc-003', status: 'pending', auto_resubmit_timeout: 60, remaining_time: 60 },
                    ];
                    process.stdout.write(JSON.stringify(tasks.map((t) => ringsOf(t).map((r) => r.id))));
                    """
                )
            )
        )
        assert out == [["countdown-mix-aaa-001"], [], ["countdown-mix-ccc-003"]]


# ---------------------------------------------------------------------------
# controls: every other ring is what it was
# ---------------------------------------------------------------------------


class TestEveryOtherRingIsWhatItWas:
    def test_a_running_countdown_has_its_ring_with_the_time_left(self) -> None:
        rings = _rings(
            {
                "task_id": "run-aaa-001",
                "status": "active",
                "auto_resubmit_timeout": 240,
                "remaining_time": 100,
            }
        )
        assert rings == [
            {
                "id": "countdown-run-aaa-001",
                "title": 'page.countdown:{"seconds":100}',
                "number": "100",
            }
        ]

    def test_a_task_in_the_background_has_its_ring_too(self) -> None:
        rings = _rings(
            {
                "task_id": "run-bbb-002",
                "status": "pending",
                "auto_resubmit_timeout": 60,
                "remaining_time": 45,
            }
        )
        assert [(r["id"], r["number"]) for r in rings] == [
            ("countdown-run-bbb-002", "45")
        ]

    def test_a_countdown_that_has_run_out_keeps_its_ring_at_zero(self) -> None:
        # the countdown is on, and it is the time that is up: the resubmit is about to happen,
        # which is not the same as a countdown that is off
        rings = _rings(
            {
                "task_id": "run-hhh-008",
                "status": "active",
                "auto_resubmit_timeout": 240,
                "remaining_time": 0,
            }
        )
        assert [(r["id"], r["number"]) for r in rings] == [
            ("countdown-run-hhh-008", "0")
        ]

    def test_a_one_second_countdown_is_a_countdown(self) -> None:
        rings = _rings(
            {"task_id": "run-ccc-003", "status": "active", "auto_resubmit_timeout": 1}
        )
        assert [r["number"] for r in rings] == ["1"]

    def test_a_task_the_list_gives_no_timeout_for_gets_the_default_ring(self) -> None:
        # the page reads a missing timeout as the default everywhere (240 s), and so does the ring
        rings = _rings({"task_id": "run-ddd-004", "status": "pending"})
        assert [(r["id"], r["number"]) for r in rings] == [
            ("countdown-run-ddd-004", "240")
        ]

    def test_a_null_timeout_is_not_read_as_off(self) -> None:
        # ``null <= 0`` is true in JavaScript; only a number can switch the countdown off
        rings = _rings(
            {
                "task_id": "run-eee-005",
                "status": "pending",
                "auto_resubmit_timeout": None,
            }
        )
        assert [r["number"] for r in rings] == ["240"]

    def test_the_ring_reads_a_countdown_that_is_already_running(self) -> None:
        rings = _rings(
            {
                "task_id": "run-fff-006",
                "status": "active",
                "auto_resubmit_timeout": 240,
                "remaining_time": 240,
            },
            live_countdown={"remaining": 77, "timeout": 240},
        )
        assert [r["number"] for r in rings] == ["77"]

    def test_a_completed_task_has_no_ring(self) -> None:
        assert (
            _rings(
                {
                    "task_id": "run-ggg-007",
                    "status": "completed",
                    "auto_resubmit_timeout": 240,
                    "remaining_time": 100,
                }
            )
            == []
        )


# ---------------------------------------------------------------------------
# the page and the panel agree on when a tab has a countdown
# ---------------------------------------------------------------------------


class TestThePanelDrawsItsTabCountdownUnderTheSameRule:
    def test_the_panel_only_draws_it_for_a_positive_timeout(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        match = re.search(
            r"if \(task\.auto_resubmit_timeout > 0\) \{\s*"
            r"const countdown = document\.createElement\('div'\)\s*"
            r"countdown\.className = 'task-tab-countdown'",
            source,
        )
        assert match, (
            "the panel's tab countdown must stay behind `auto_resubmit_timeout > 0`"
        )
