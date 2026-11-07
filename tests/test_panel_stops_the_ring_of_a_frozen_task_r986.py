"""R986 回归护栏：通过接口冻结的任务，面板不再为它显示和计算倒计时，和网页一样。

背景：``POST /api/tasks/<id>/freeze`` 把任务的倒计时关掉（``auto_resubmit_timeout`` 变成 0）。网页在下一次
任务列表里看到 0 就清掉这个任务的倒计时；面板的标签只在任务状态变化时重建，冻结不改状态，
``updateTabCountdowns`` 又只处理大于 0 的倒计时，于是圆环和它的计时状态一直留着、继续倒数，到零时还去
问服务端要不要替它作答（R955 的询问让它最后不作答，但这一趟和那个倒数都是假的）。用户选定（17A）：
``updateTabCountdowns`` 和重建标签时，倒计时不大于 0 的任务都交给 ``stopTabCountdownOf``，去掉计时
状态（旧式的 interval 也清掉）、让共享的计时器在没有任务时停下，并移除圆环。

这个模块在 Node 里运行面板真实的 ``updateTabCountdowns``、``stopTabCountdownOf``、``tickTabCountdown``，
并检查重建标签的接线。
"""

from __future__ import annotations

import json
import unittest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

FUNCTIONS = (
    "setTabCountdownTotal",
    "updateTabCountdowns",
    "stopTabCountdownOf",
    "tickTabCountdown",
)

PRELUDE = """
const calls = [];
const removed = [];
const ring = id => ({ remove() { removed.push(id); } });
const elements = {
  'tab-countdown-a': ring('a'),
  'tab-countdown-progress-b': {},
  'tab-countdown-b': ring('b'),
};
const document = { getElementById: id => elements[id] || null, hidden: false };
let allTasks = [];
let tabCountdownTimers = {};
let tabCountdownRemaining = {};
function startTabCountdown(taskId) { calls.push('start:' + taskId); }
function computeRemainingForTask() { return 100; }
function stopSharedTabCountdownTickerIfIdle() { calls.push('tickerIdleCheck'); }
function clearInterval(id) { calls.push('clearInterval:' + id); }
function computeTabCountdownRemaining() { return { deadline: null, computedRemaining: 0 }; }
function answerTaskWhoseTabCountdownEnded(taskId) { calls.push('answer:' + taskId); }
function renderTabCountdown() {}
function state() {
  return { timers: Object.keys(tabCountdownTimers), remaining: tabCountdownRemaining, removed, calls };
}
"""


def _run(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in FUNCTIONS)
    return json.loads(_run_node(PRELUDE + parts + "\n" + case_js))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAFrozenTask(unittest.TestCase):
    def test_it_loses_its_ticking_state_and_its_ring_and_the_others_keep_theirs(
        self,
    ) -> None:
        result = _run(
            """
            tabCountdownTimers = { a: { totalSeconds: 240, remaining: 50 }, b: { totalSeconds: 240, remaining: 60 } };
            tabCountdownRemaining = { a: 50, b: 60 };
            updateTabCountdowns([
              { task_id: 'a', auto_resubmit_timeout: 0 },
              { task_id: 'b', auto_resubmit_timeout: 240 },
            ]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["timers"], ["b"])
        self.assertEqual(result["remaining"], {"b": 60})
        self.assertEqual(result["removed"], ["a"])
        self.assertEqual(result["calls"], ["tickerIdleCheck"])

    def test_the_ticker_no_longer_answers_it(self) -> None:
        result = _run(
            """
            tabCountdownTimers = { a: { totalSeconds: 240, remaining: 1 } };
            updateTabCountdowns([{ task_id: 'a', auto_resubmit_timeout: 0 }]);
            tickTabCountdown('a');
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertNotIn("answer:a", result["calls"])

    def test_control_a_countdown_left_running_is_answered_at_zero(self) -> None:
        result = _run(
            """
            tabCountdownTimers = { a: { totalSeconds: 240, remaining: 1 } };
            tickTabCountdown('a');
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertIn("answer:a", result["calls"])

    def test_an_old_style_interval_is_cleared(self) -> None:
        result = _run(
            """
            tabCountdownTimers = { a: 17 };
            stopTabCountdownOf('a');
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["calls"], ["clearInterval:17", "tickerIdleCheck"])
        self.assertEqual(result["timers"], [])

    def test_a_task_without_a_countdown_is_left_quiet(self) -> None:
        result = _run(
            """
            updateTabCountdowns([{ task_id: 'c', auto_resubmit_timeout: 0 }]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(
            result, {"timers": [], "remaining": {}, "removed": [], "calls": []}
        )

    def test_control_a_running_task_without_a_timer_is_started(self) -> None:
        result = _run(
            """
            updateTabCountdowns([{ task_id: 'b', auto_resubmit_timeout: 240 }]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["calls"], ["start:b"])
        self.assertEqual(result["removed"], [])


class TestTheRebuiltTabs(unittest.TestCase):
    def test_rebuilding_the_tabs_also_stops_a_frozen_task(self) -> None:
        render = _extract_function(_vscode_source(), "renderTaskTabs")
        self.assertIn(
            "      } else {\n        stopTabCountdownOf(task.task_id)\n      }", render
        )


if __name__ == "__main__":
    unittest.main()
