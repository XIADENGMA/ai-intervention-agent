"""R931 回归护栏：手动切换任务不会被切换之前发出的任务列表撤回，切换期间的读取也不会丢。

背景：

点标签时 ``switchTask`` 先在本地切到新任务，再 ``POST /activate`` 告诉服务端；``isManualSwitching``
锁住 200 ms，期间 ``fetchAndApplyTasks`` 不读任务列表，免得服务端还没处理激活时的列表把切换撤回。
可锁只拦住了新发出的读取：

- 切换之前已经发出、切换之后才回来的列表照样被应用。它还写着上一个任务是当前任务，
  ``updateTasksList`` 于是把当前任务改回去；新任务的详情回来时已经不是当前任务，被当成过期的
  丢掉。页面停在上一个任务上，标签却是用户刚点的那个之前的高亮，直到下一次读取。SSE 每个事件都会
  触发一次读取（页面加载时就有两次：第一次轮询和流打开时的补读），点标签时正好有一次在路上并不少见。
  真实浏览器里复现过：加载后立刻切换，切换被撤回，新任务的详情一直没显示。
- 锁住期间到来的读取直接作废，没有补上：激活之后服务端推送的事件、同一时刻新建的任务，都要等
  下一次事件或 30 s 一次的轮询才出现。
- 锁固定 200 ms，和激活请求无关：激活慢于 200 ms 时（手机经局域网访问），锁放开后的读取仍然
  写着上一个任务，切换照样被撤回，等激活生效再切回来。

现在：每次手动切换计一次数，读取回来时如果中间有过手动切换、或者锁还没放开，这份列表不应用；
锁住期间拒绝和作废的读取在锁放开时补读一次（其中有来自 SSE 的，就按 SSE 读，隐藏的页面也读），
切换已经结束这份列表才回来的，立刻重读一次；
锁一直持续到服务端对激活有了答复（接受或拒绝）并且至少 200 ms，只有最后一次切换能放开它，
最长 15 s（激活请求本身 10 s 超时），不会因为请求挂住而永远锁着。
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
