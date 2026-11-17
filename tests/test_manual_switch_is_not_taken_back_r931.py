"""手动切换任务后，迟到的任务列表不得撤回切换或丢更新。

切换期间或之后返回的旧列表不应用；拒绝/作废的读取在锁放开后补一次。
锁持续到 ``/activate`` 有响应且至少 200 ms，最长 15 s。
"""

from __future__ import annotations

import json
import unittest

from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    MULTI_TASK_JS,
    _node_available,
    _poll_harness,
    _run_node,
)
from tests.test_multi_task_tab_active_sync_loop_r610 import _extract_function_body

HELPERS = """
fetchWithTimeout = (url, options) => fetch(url, options);
const requests = window.__fetchRequests;
function open(path) {
  return requests.filter((r) => r.url === path && !r.answered && !r.abortedBySignal);
}
function answer(request, body) {
  request.answered = true;
  request.resolve({ ok: true, status: 200, json: async () => body });
}
async function settle() {
  for (let i = 0; i < 40; i += 1) await Promise.resolve();
}
function runTimers(delay) {
  for (const timer of window.__timeouts.filter((t) => !t.cleared && !t.ran && t.delay === delay)) {
    timer.ran = true;
    timer.fn();
  }
}
function list(active) {
  return {
    success: true,
    stats: {},
    tasks: ['A', 'B', 'C'].map((id) => ({
      task_id: id,
      status: id === active ? 'active' : 'pending',
      auto_resubmit_timeout: 0,
    })),
  };
}
window.currentTasks = list('A').tasks;
activeTaskId = 'A';
window.activeTaskId = 'A';
function report(extra) {
  process.stdout.write(JSON.stringify(extra || {}));
}
"""


def _run(case_js: str) -> dict:
    return json.loads(_run_node(_poll_harness(HELPERS + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAListAskedForBeforeTheSwitch(unittest.TestCase):
    def test_it_does_not_take_the_switch_back(self) -> None:
        result = _run(
            """
            const inFlight = fetchAndApplyTasks('sse');
            switchTask('B');
            answer(open('/api/tasks')[0], list('A'));
            await settle();
            report({ active: activeTaskId, applied: await inFlight });
            """
        )
        self.assertEqual(result, {"active": "B", "applied": False})

    def test_the_list_is_read_again_once_the_switch_settles(self) -> None:
        result = _run(
            """
            const inFlight = fetchAndApplyTasks('sse');
            switchTask('B');
            answer(open('/api/tasks')[0], list('A'));
            await inFlight;
            answer(open('/api/tasks/B/activate')[0], { success: true });
            await settle();
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            const again = open('/api/tasks');
            answer(again[0], list('B'));
            await settle();
            report({ reads: again.length, active: activeTaskId, locked: isManualSwitching });
            """
        )
        self.assertEqual(result, {"reads": 1, "active": "B", "locked": False})

    def test_one_that_comes_back_after_the_switch_settled_is_read_again_at_once(
        self,
    ) -> None:
        result = _run(
            """
            const inFlight = fetchAndApplyTasks('poll');
            switchTask('B');
            answer(open('/api/tasks/B/activate')[0], { success: true });
            await settle();
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            const lockedAfterSettle = isManualSwitching;
            answer(open('/api/tasks')[0], list('A'));
            const applied = await inFlight;
            runTimers(0);
            await settle();
            report({
              lockedAfterSettle,
              applied,
              active: activeTaskId,
              rereads: open('/api/tasks').length,
            });
            """
        )
        self.assertEqual(
            result,
            {"lockedAfterSettle": False, "applied": False, "active": "B", "rereads": 1},
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheLockFollowsTheActivation(unittest.TestCase):
    def test_it_holds_until_the_server_answered_the_activation(self) -> None:
        result = _run(
            """
            switchTask('B');
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            const lockedBeforeAnswer = isManualSwitching;
            const readDuringLock = await fetchAndApplyTasks('poll');
            const listsDuringLock = open('/api/tasks').length;
            answer(open('/api/tasks/B/activate')[0], { success: true });
            await settle();
            report({
              lockedBeforeAnswer,
              readDuringLock,
              listsDuringLock,
              lockedAfter: isManualSwitching,
              readsAfter: open('/api/tasks').length,
            });
            """
        )
        self.assertEqual(
            result,
            {
                "lockedBeforeAnswer": True,
                "readDuringLock": False,
                "listsDuringLock": 0,
                "lockedAfter": False,
                "readsAfter": 1,
            },
        )

    def test_a_refused_activation_releases_it_too(self) -> None:
        result = _run(
            """
            switchTask('B');
            answer(open('/api/tasks/B/activate')[0], { success: false, error: 'refused' });
            await settle();
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            report({ locked: isManualSwitching });
            """
        )
        self.assertEqual(result, {"locked": False})

    def test_only_the_last_of_quick_switches_releases_it(self) -> None:
        result = _run(
            """
            switchTask('B');
            switchTask('C');
            answer(open('/api/tasks/B/activate')[0], { success: true });
            await settle();
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            const lockedWhileCPending = isManualSwitching;
            answer(open('/api/tasks/C/activate')[0], { success: true });
            await settle();
            report({ lockedWhileCPending, lockedAfter: isManualSwitching, active: activeTaskId });
            """
        )
        self.assertEqual(
            result, {"lockedWhileCPending": True, "lockedAfter": False, "active": "C"}
        )

    def test_an_earlier_switch_answered_late_does_not_release_the_next_one(
        self,
    ) -> None:
        result = _run(
            """
            switchTask('B');
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            switchTask('C');
            answer(open('/api/tasks/B/activate')[0], { success: true });
            await settle();
            const lockedWhileCPending = isManualSwitching;
            answer(open('/api/tasks/C/activate')[0], { success: true });
            await settle();
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            report({ lockedWhileCPending, lockedAfter: isManualSwitching, active: activeTaskId });
            """
        )
        self.assertEqual(
            result, {"lockedWhileCPending": True, "lockedAfter": False, "active": "C"}
        )

    def test_an_activation_that_throws_at_once_releases_it_after_the_minimum(
        self,
    ) -> None:
        result = _run(
            """
            fetchWithTimeout = (url, options) => {
              if (String(url).endsWith('/activate')) throw new Error('refused before sending');
              return fetch(url, options);
            };
            switchTask('B');
            await settle();
            const lockedAtOnce = isManualSwitching;
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            report({ lockedAtOnce, locked: isManualSwitching });
            """
        )
        self.assertEqual(result, {"lockedAtOnce": True, "locked": False})

    def test_an_activation_that_never_answers_cannot_hold_it_for_ever(self) -> None:
        result = _run(
            """
            switchTask('B');
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            const lockedAtMinimum = isManualSwitching;
            runTimers(MANUAL_SWITCH_LOCK_MAX_MS);
            await settle();
            report({ lockedAtMinimum, lockedAtCap: isManualSwitching });
            """
        )
        self.assertEqual(result, {"lockedAtMinimum": True, "lockedAtCap": False})


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestHeldReads(unittest.TestCase):
    def test_without_a_held_read_the_switch_reads_nothing_extra(self) -> None:
        result = _run(
            """
            switchTask('B');
            answer(open('/api/tasks/B/activate')[0], { success: true });
            await settle();
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            report({ lists: requests.filter((r) => r.url === '/api/tasks').length });
            """
        )
        self.assertEqual(result, {"lists": 0})

    def test_a_stream_event_held_by_the_switch_is_read_also_in_a_hidden_page(
        self,
    ) -> None:
        result = _run(
            """
            switchTask('B');
            document.hidden = true;
            await fetchAndApplyTasks('sse');
            answer(open('/api/tasks/B/activate')[0], { success: true });
            await settle();
            runTimers(MANUAL_SWITCH_LOCK_MS);
            await settle();
            report({ lists: open('/api/tasks').length });
            """
        )
        self.assertEqual(result, {"lists": 1})


class TestSourceContract(unittest.TestCase):
    def _source(self) -> str:
        return MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_a_list_is_checked_against_switches_before_it_is_applied(self) -> None:
        body = _extract_function_body(self._source(), "fetchAndApplyTasks")
        check = body.find("switchSeqAtRequest !== manualSwitchSeq")
        apply = body.find("updateTasksList(data.tasks)")
        self.assertGreater(check, -1)
        self.assertGreater(apply, check)

    def test_the_cap_outlasts_the_activation_request(self) -> None:
        source = self._source()
        self.assertIn("const MANUAL_SWITCH_LOCK_MAX_MS = 15000;", source)
        body = _extract_function_body(source, "switchTask")
        self.assertIn("/activate`", body)
        self.assertIn("10000", body)


if __name__ == "__main__":
    unittest.main()
