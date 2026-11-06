"""R929 回归护栏：页面记住每个任务的选项；换任务时不把别的任务的复选框留在屏幕上，不在屏幕上时
被提交的任务用得上保存的勾选。

背景：

``GET /api/tasks`` 的任务列表只带 100 字的提示预览，不带选项和推荐。页面上却有两处代码从列表里
的任务对象读选项，所以都从没生效过：

- ``switchTask`` 先用列表里的任务信息立刻更新界面，可 ``cachedTask.predefined_options`` 永远
  不存在：新任务的详情回来之前（一次 ``loadTaskDetails`` 往返），新任务的提示下面摆着上一个
  任务的复选框，这时勾选或点「提交」，上一个任务的勾选就作为新任务的回答发出去；
- ``collectSelectedOptionsForTask`` 给不在屏幕上的任务的分支（R715：保存的勾选优先，其次 AI
  推荐）也从列表里找选项，永远找不到：在一个任务上勾好、切走，等页面提交它时只发 resubmit
  prompt，勾选丢了。页面在倒计时走完、而别的任务在屏幕上时并不提交它；轮到它时才提交，服务端在
  屏幕上的任务答完之后轮到它时，提交发生在页面切过去之前，走的正是这个分支。（这段原先写成
  「倒计时到期就提交」，在 R936 里更正。）

轮询发现服务端的当前任务换了（上一个完成、下一个顶上）时也一样：新任务成了当前任务，屏幕上
还是上一个任务的复选框，直到新任务的详情回来。

契约：

- 每次拿到一个任务的详情，就记下它的选项和推荐（``rememberTaskOptionSet``）；详情回来时用户
  已经切走也记，但不动屏幕；任务完成或从列表里消失时随其他本地状态一起清掉
  （``clearTaskLocalState``）；已经完成或不在列表里的任务不记。
- 当前任务换了（点标签、深链、提交后自动切换，或者轮询发现从一个任务换到另一个任务），在它的
  详情回来之前：屏幕上已经是这个任务的复选框就不动；否则显示记下的选项（带保存的勾选），没记下
  就先什么都不显示，绝不把别的任务的复选框留在这个任务下面。
- 首屏从「没有当前任务」到第一个任务时不动：那时屏幕上的选项是 ``loadConfig`` 为这个任务画的。
- 不在屏幕上时被提交的任务，用记下的选项和推荐比较保存的勾选：和推荐不同就发出去；和推荐
  相同，或者从没看过这个任务（用户也就不可能勾过），就是没有作答。
"""

from __future__ import annotations

import json
import re
import unittest

from tests.test_auto_submit_recommended_options_r715 import WEB_PRELUDE, _web_source
from tests.test_auto_submit_untouched_recommendation_r924 import LIVE_DOM
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _poll_harness,
    _run_node,
)
from tests.test_multi_task_tab_active_sync_loop_r610 import _extract_function_body

DETAILS = """
const details = {
  A: { task_id: 'A', prompt: 'task A', predefined_options: ['a0', 'a1'],
       predefined_options_defaults: [false, false], auto_resubmit_timeout: 0 },
  B: { task_id: 'B', prompt: 'task B', predefined_options: ['b0', 'b1'],
       predefined_options_defaults: [true, false], auto_resubmit_timeout: 0 },
};
// Details of the tasks in this set wait until the test calls held[id]().
const holdDetails = new Set();
const held = {};
fetchWithTimeout = (url) => {
  const path = String(url);
  const id = path.startsWith('/api/tasks/') ? path.slice('/api/tasks/'.length) : '';
  if (!id || id.includes('/')) {
    return Promise.resolve({ ok: true, status: 200, json: async () => ({ success: true }) });
  }
  const reply = { ok: true, status: 200, json: async () => ({ success: true, task: details[id] }) };
  if (!holdDetails.has(id)) return Promise.resolve(reply);
  return new Promise((resolve) => {
    held[id] = () => resolve(reply);
  });
};
async function settle() {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}
function onScreen(c) {
  const boxes = c.querySelectorAll('input[type="checkbox"]');
  return {
    rendered: c.dataset.renderedTaskId,
    labels: boxes.map((b) => b.value),
    checked: boxes.map((b) => b.checked),
  };
}
function tick(c, index) {
  const b = box(c, index);
  b.checked = true;
  handleRealtimeOptionsAutosave({ target: b, currentTarget: c });
}
function remembered(taskId) {
  const sets = window.taskOptionSets;
  return (sets && sets[taskId]) || null;
}
"""


def _run(case_js: str) -> dict:
    return json.loads(
        _run_node(_poll_harness(WEB_PRELUDE + LIVE_DOM + DETAILS + case_js))
    )


A_SHOWN = {"labels": ["a0", "a1"]}
NOTHING = {"labels": [], "checked": []}


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestSwitchShowsTheNextTasksOwnOptions(unittest.TestCase):
    def test_a_task_seen_before_shows_its_options_and_saved_ticks_at_once(self) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [{ task_id: 'A', status: 'active' }, { task_id: 'B', status: 'pending' }];
            setActiveTaskId('B');
            await loadTaskDetails('B');
            tick(c, 1);
            setActiveTaskId('A');
            await loadTaskDetails('A');
            holdDetails.add('B');
            switchTask('B');
            const during = onScreen(c);
            held.B();
            await settle();
            report({ during, after: onScreen(c) });
            """
        )
        expected = {"rendered": "B", "labels": ["b0", "b1"], "checked": [True, True]}
        self.assertEqual(result["during"], expected)
        self.assertEqual(result["after"], expected)

    def test_a_task_never_seen_shows_no_options_until_its_details_arrive(self) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [{ task_id: 'A', status: 'active' }, { task_id: 'B', status: 'pending' }];
            setActiveTaskId('A');
            await loadTaskDetails('A');
            tick(c, 1);
            holdDetails.add('B');
            switchTask('B');
            const during = onScreen(c);
            held.B();
            await settle();
            report({ during, after: onScreen(c), savedA: taskOptionsStates.A || null });
            """
        )
        self.assertEqual(result["during"], dict(NOTHING, rendered="B"))
        self.assertEqual(
            result["after"],
            {"rendered": "B", "labels": ["b0", "b1"], "checked": [True, False]},
        )
        self.assertEqual(result["savedA"], [False, True])

    def test_a_failure_while_showing_options_does_not_stop_the_switch(self) -> None:
        result = _run(
            """
            const broken = { dataset: { renderedTaskId: 'A' }, querySelectorAll() { return []; } };
            mount(broken);
            window.currentTasks = [{ task_id: 'A', status: 'active' }, { task_id: 'B', status: 'pending' }];
            setActiveTaskId('A');
            const asked = [];
            const answerFor = fetchWithTimeout;
            fetchWithTimeout = (url, options) => {
              asked.push(String(url));
              return answerFor(url, options);
            };
            switchTask('B');
            await settle();
            report({ active: activeTaskId, asked });
            """
        )
        self.assertEqual(result["active"], "B")
        self.assertIn("/api/tasks/B/activate", result["asked"])
        self.assertIn("/api/tasks/B", result["asked"])

    def test_clicking_the_active_tab_leaves_its_boxes_alone(self) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [{ task_id: 'A', status: 'active' }];
            setActiveTaskId('A');
            updateOptionsDisplay(['a0', 'a1'], [false, false]);
            box(c, 0).checked = true;
            holdDetails.add('A');
            switchTask('A');
            report({ during: onScreen(c) });
            """
        )
        self.assertEqual(
            result["during"],
            {"rendered": "A", "labels": ["a0", "a1"], "checked": [True, False]},
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestServerDrivenSwitch(unittest.TestCase):
    def test_when_the_server_moves_on_the_previous_tasks_boxes_do_not_stay(
        self,
    ) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [{ task_id: 'A', status: 'active' }, { task_id: 'B', status: 'pending' }];
            setActiveTaskId('A');
            await loadTaskDetails('A');
            holdDetails.add('B');
            updateTasksList([
              { task_id: 'A', status: 'completed', auto_resubmit_timeout: 0 },
              { task_id: 'B', status: 'active', auto_resubmit_timeout: 0 },
            ]);
            const during = onScreen(c);
            held.B();
            await settle();
            report({ during, after: onScreen(c), active: activeTaskId });
            """
        )
        self.assertEqual(result["active"], "B")
        self.assertEqual(result["during"], dict(NOTHING, rendered="B"))
        self.assertEqual(
            result["after"],
            {"rendered": "B", "labels": ["b0", "b1"], "checked": [True, False]},
        )

    def test_the_first_task_keeps_the_options_load_config_rendered(self) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [];
            activeTaskId = null;
            updateOptionsDisplay(['a0', 'a1'], [true, false]);
            holdDetails.add('A');
            updateTasksList([{ task_id: 'A', status: 'active', auto_resubmit_timeout: 0 }]);
            report({ during: onScreen(c), active: activeTaskId });
            """
        )
        self.assertEqual(result["active"], "A")
        self.assertEqual(
            result["during"],
            {"rendered": "", "labels": ["a0", "a1"], "checked": [True, False]},
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestBackgroundCountdown(unittest.TestCase):
    def test_ticks_saved_on_a_task_seen_before_are_its_answer(self) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [{ task_id: 'A', status: 'active' }, { task_id: 'B', status: 'pending' }];
            setActiveTaskId('A');
            await loadTaskDetails('A');
            tick(c, 1);
            switchTask('B');
            await settle();
            await autoSubmitTask('A');
            report();
            """
        )
        self.assertEqual(
            result["submissions"], [{"taskId": "A", "text": "", "options": ["a1"]}]
        )

    def test_untouched_or_never_seen_background_tasks_send_no_answer(self) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [
              { task_id: 'A', status: 'pending' },
              { task_id: 'B', status: 'active' },
              { task_id: 'C', status: 'pending' },
            ];
            setActiveTaskId('B');
            await loadTaskDetails('B');
            switchTask('A');
            await settle();
            await autoSubmitTask('B');
            await autoSubmitTask('C');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [
                {"taskId": "B", "text": "RESUBMIT", "options": []},
                {"taskId": "C", "text": "RESUBMIT", "options": []},
            ],
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestRememberedOptionSets(unittest.TestCase):
    def test_details_that_arrive_after_a_switch_are_remembered_but_not_shown(
        self,
    ) -> None:
        result = _run(
            """
            const c = makeLiveContainer();
            mount(c);
            window.currentTasks = [{ task_id: 'A', status: 'pending' }, { task_id: 'B', status: 'active' }];
            setActiveTaskId('B');
            await loadTaskDetails('B');
            holdDetails.add('A');
            const late = loadTaskDetails('A');
            held.A();
            await late;
            await settle();
            report({ screen: onScreen(c), rememberedA: remembered('A') });
            """
        )
        self.assertEqual(
            result["screen"],
            {"rendered": "B", "labels": ["b0", "b1"], "checked": [True, False]},
        )
        self.assertEqual(
            result["rememberedA"],
            {"options": ["a0", "a1"], "defaults": [False, False]},
        )

    def test_sets_are_dropped_with_the_task_and_never_kept_for_closed_ones(
        self,
    ) -> None:
        result = _run(
            """
            window.currentTasks = [{ task_id: 'A', status: 'active' }];
            rememberTaskOptionSet('A', ['a0'], [true]);
            const kept = remembered('A');
            clearTaskLocalState('A');
            const afterClear = remembered('A');
            window.currentTasks = [{ task_id: 'A', status: 'completed' }];
            rememberTaskOptionSet('A', ['a0'], [true]);
            const forCompleted = remembered('A');
            rememberTaskOptionSet('gone', ['x'], [false]);
            rememberTaskOptionSet('', ['x'], [false]);
            report({ kept, afterClear, forCompleted, keys: Object.keys(window.taskOptionSets || {}) });
            """
        )
        self.assertEqual(result["kept"], {"options": ["a0"], "defaults": [True]})
        self.assertIsNone(result["afterClear"])
        self.assertIsNone(result["forCompleted"])
        self.assertEqual(result["keys"], [])


class TestSourceContract(unittest.TestCase):
    def test_switch_no_longer_reads_options_from_the_task_list(self) -> None:
        body = _extract_function_body(_web_source(), "switchTask")
        self.assertNotIn("cachedTask.predefined_options", body)
        self.assertIn("showRememberedOptionsOfActiveTask();", body)

    def test_background_countdown_reads_the_remembered_set(self) -> None:
        body = _extract_function_body(_web_source(), "collectSelectedOptionsForTask")
        self.assertIn("taskOptionSets[", body)
        self.assertNotIn("task.predefined_options", body)

    def test_details_are_remembered_before_the_stale_check(self) -> None:
        body = _extract_function_body(_web_source(), "loadTaskDetails")
        remember = body.find("rememberTaskOptionSet(")
        stale = body.find("if (taskId !== activeTaskId)")
        self.assertGreater(remember, -1)
        self.assertGreater(stale, remember)

    def test_the_set_is_cleared_with_the_rest_of_a_tasks_local_state(self) -> None:
        body = _extract_function_body(_web_source(), "clearTaskLocalState")
        self.assertIn("delete taskOptionSets[normalizedTaskId];", body)

    def test_a_server_driven_switch_only_counts_from_one_task_to_another(self) -> None:
        body = _extract_function_body(_web_source(), "updateTasksList")
        self.assertRegex(
            body,
            re.compile(
                r"if \(oldActiveTaskId\) showRememberedOptionsOfActiveTask\(\);"
            ),
        )


if __name__ == "__main__":
    unittest.main()
