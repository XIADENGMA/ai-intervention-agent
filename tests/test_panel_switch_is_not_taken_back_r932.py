"""R932 回归护栏：VS Code 面板上切换任务不会被轮询撤回（R931 在面板上的同一个问题）。

背景：

面板的 ``switchToTask`` 先在本地切到新任务，再 ``POST /activate``，激活成功后要一次刷新。面板的
轮询却以服务端为准：``pollAllData`` 把任务列表里 ``status == "active"`` 的任务设成当前任务，
``pollConfig`` 又把 ``/api/config``（服务端的当前任务）设成当前任务并画出它的内容。激活还没被
服务端处理时，任何一次轮询（切换之前就发出、之后才回来的那次，或者正好赶上的那次）都写着上一个
任务，于是把切换撤回、画回上一个任务；激活之后要的那次刷新若碰上这次轮询还没结束（``pollingInFlight``），
直接被跳过，面板就停在上一个任务上，直到下一次轮询（SSE 连着时是 30 s 的兜底）。另外，连续快速切换
时，前一次切换的激活失败会把当前任务恢复成它之前的那个，连后一次切换一起撤回。

现在：每次切换计一次数，并记下哪一次切换的激活还没有答复。轮询开始之后有过切换、或者有切换还没
答复时，这次轮询不改当前任务、不画它拿到的配置（任务列表和标签照常更新）；切换答复之后，这样
被拦下的轮询会要一次新的刷新（还没答复时，由切换自己在答复后要）。激活失败时，只有当这次切换
仍是最后一次时才恢复之前的任务，并且同样要一次刷新。
"""

from __future__ import annotations

import json
import re
import unittest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

PRELUDE = """
const SERVER_URL = 'http://server';
const POLL_TASKS_TIMEOUT_MS = 6000;
const POLL_CONFIG_TIMEOUT_MS = 6000;
const POLL_IDLE_MS = 8000;
let pollingInFlight = false;
let pollingRunId = 0;
let activePollingRunId = 0;
let pollAbortController = null;
let pollSuggestedDelayMs = null;
let panelSwitchSeq = 0;
let panelSwitchUnanswered = 0;
let serverTimeOffset = 0;
let taskDeadlines = {};
let tabCountdownRemaining = {};
let allTasks = [];
let lastTaskIds = new Set();
let hasInitializedTaskIdTracking = true;
let serverUnreachableBeforeTracking = false;
let activeTaskId = 'A';
let currentConfig = { task_id: 'A', has_content: true, prompt: 'task A' };
const drawn = [];
let refreshes = 0;
const vscode = { postMessage() {} };
const document = { hidden: false, querySelectorAll() { return []; } };
function t(key) { return key; }
function log() {}
function logError() {}
function showToast() {}
function renderTaskTabs() {}
function hideTabs() {}
function showNoContent() {}
function syncServerLanguage() {}
function applyServerLanguage() {}
function updateServerStatus() {}
function handleTasksPollFailure() { return false; }
function saveLocalStateForTask() {}
function restoreLocalStateForTask() {}
function pickFallbackTaskId() { return ''; }
async function fetchTaskDetailAsConfig() { return null; }
function updateUI(config) { currentConfig = config; drawn.push(config.task_id); }
function requestImmediateRefresh() { refreshes += 1; }

const timers = [];
globalThis.setTimeout = (fn, delay) => { timers.push({ fn, delay }); return timers.length; };
globalThis.clearTimeout = () => {};
function runTimers(delay) {
  for (const timer of timers.splice(0)) {
    if (timer.delay === delay) timer.fn();
    else timers.push(timer);
  }
}

const requests = [];
globalThis.fetch = (url) => new Promise((resolve, reject) => {
  requests.push({ url: String(url).replace(SERVER_URL, ''), resolve, reject });
});
function take(path) {
  const index = requests.findIndex((r) => r.url === path);
  if (index < 0) throw new Error('no request for ' + path + ': ' + JSON.stringify(requests.map((r) => r.url)));
  return requests.splice(index, 1)[0];
}
function answer(path, body, status) {
  const code = status || 200;
  take(path).resolve({ ok: code < 400, status: code, json: async () => body });
}
async function settle() {
  for (let i = 0; i < 40; i += 1) await Promise.resolve();
}
function tasks(active) {
  return {
    success: true,
    stats: { active: 1, pending: 2, total: 3 },
    tasks: ['A', 'B', 'C'].map((id) => ({ task_id: id, status: id === active ? 'active' : 'pending' })),
  };
}
function config(id) {
  return { task_id: id, has_content: true, prompt: 'task ' + id };
}
function report(extra) {
  process.stdout.write(JSON.stringify(Object.assign(
    { active: activeTaskId, drawn, refreshes, unanswered: panelSwitchUnanswered },
    extra || {},
  )));
}
"""


def _run(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(
        _extract_function(source, name)
        for name in ("pollAllData", "pollConfig", "switchToTask")
    )
    script = (
        "(async () => {\n"
        + PRELUDE
        + "\n"
        + parts
        + "\n"
        + case_js
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAPollDuringASwitch(unittest.TestCase):
    def test_a_task_list_asked_for_before_the_switch_does_not_take_it_back(
        self,
    ) -> None:
        result = _run(
            """
            const poll = pollAllData('poll');
            switchToTask('B');
            answer('/api/tasks', tasks('A'));
            await settle();
            const duringSwitch = activeTaskId;
            await poll;
            runTimers(0);
            const refreshesWhileUnanswered = refreshes;
            answer('/api/tasks/B/activate', { success: true });
            await settle();
            report({ duringSwitch, refreshesWhileUnanswered });
            """
        )
        self.assertEqual(result["duringSwitch"], "B")
        self.assertEqual(result["active"], "B")
        self.assertEqual(result["drawn"], [])
        self.assertEqual(result["refreshesWhileUnanswered"], 0)
        self.assertEqual(result["refreshes"], 1)
        self.assertEqual(result["unanswered"], 0)

    def test_a_poll_that_runs_while_the_activation_is_unanswered_does_not_take_it_back(
        self,
    ) -> None:
        result = _run(
            """
            switchToTask('B');
            const poll = pollAllData('poll');
            answer('/api/tasks', tasks('A'));
            await poll;
            report();
            """
        )
        self.assertEqual(result["active"], "B")
        self.assertEqual(result["drawn"], [])

    def test_a_fallback_config_that_comes_back_after_the_switch_is_not_drawn(
        self,
    ) -> None:
        result = _run(
            """
            pickFallbackTaskId = () => 'A';
            fetchTaskDetailAsConfig = async () => {
              switchToTask('B');
              return config('A');
            };
            const poll = pollAllData('poll');
            answer('/api/tasks', tasks('A'));
            await settle();
            answer('/api/config', {}, 500);
            await poll;
            report();
            """
        )
        self.assertEqual(result["active"], "B")
        self.assertEqual(result["drawn"], [])

    def test_a_config_that_comes_back_after_the_switch_is_not_drawn(self) -> None:
        result = _run(
            """
            const poll = pollAllData('poll');
            answer('/api/tasks', tasks('A'));
            await settle();
            switchToTask('B');
            answer('/api/config', config('A'));
            await poll;
            report();
            """
        )
        self.assertEqual(result["active"], "B")
        self.assertEqual(result["drawn"], [])

    def test_a_poll_held_back_after_the_switch_was_answered_asks_for_a_fresh_one(
        self,
    ) -> None:
        result = _run(
            """
            const poll = pollAllData('poll');
            switchToTask('B');
            answer('/api/tasks/B/activate', { success: true });
            await settle();
            const afterActivation = refreshes;
            answer('/api/tasks', tasks('A'));
            await poll;
            runTimers(0);
            report({ afterActivation });
            """
        )
        self.assertEqual(result["afterActivation"], 1)
        self.assertEqual(result["refreshes"], 2)
        self.assertEqual(result["active"], "B")

    def test_with_no_switch_pending_the_panel_follows_the_server_as_before(
        self,
    ) -> None:
        result = _run(
            """
            switchToTask('B');
            answer('/api/tasks/B/activate', { success: true });
            await settle();
            let poll = pollAllData('poll');
            answer('/api/tasks', tasks('B'));
            await settle();
            answer('/api/config', config('B'));
            await poll;
            poll = pollAllData('poll');
            answer('/api/tasks', tasks('C'));
            await settle();
            answer('/api/config', config('C'));
            await poll;
            report();
            """
        )
        self.assertEqual(result["drawn"], ["B", "C"])
        self.assertEqual(result["active"], "C")


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAFailedSwitch(unittest.TestCase):
    def test_an_earlier_switch_that_fails_does_not_undo_a_later_one(self) -> None:
        result = _run(
            """
            switchToTask('B');
            switchToTask('C');
            answer('/api/tasks/B/activate', { success: false }, 404);
            await settle();
            const afterEarlierFailed = activeTaskId;
            answer('/api/tasks/C/activate', { success: true });
            await settle();
            report({ afterEarlierFailed });
            """
        )
        self.assertEqual(result["afterEarlierFailed"], "C")
        self.assertEqual(result["active"], "C")
        self.assertEqual(result["unanswered"], 0)

    def test_an_earlier_switch_whose_request_throws_does_not_undo_a_later_one(
        self,
    ) -> None:
        result = _run(
            """
            switchToTask('B');
            switchToTask('C');
            take('/api/tasks/B/activate').reject(new TypeError('Failed to fetch'));
            await settle();
            report();
            """
        )
        self.assertEqual(result["active"], "C")

    def test_a_refused_switch_goes_back_and_asks_for_a_fresh_poll(self) -> None:
        result = _run(
            """
            switchToTask('B');
            answer('/api/tasks/B/activate', { success: false }, 404);
            await settle();
            report();
            """
        )
        self.assertEqual(result["active"], "A")
        self.assertEqual(result["refreshes"], 1)
        self.assertEqual(result["unanswered"], 0)

    def test_a_switch_whose_request_throws_is_no_longer_unanswered(self) -> None:
        result = _run(
            """
            switchToTask('B');
            take('/api/tasks/B/activate').reject(new TypeError('Failed to fetch'));
            await settle();
            report();
            """
        )
        self.assertEqual(result["active"], "A")
        self.assertEqual(result["refreshes"], 1)
        self.assertEqual(result["unanswered"], 0)


class TestSourceContract(unittest.TestCase):
    def test_the_poll_checks_for_a_switch_before_taking_the_servers_active_task(
        self,
    ) -> None:
        body = _extract_function(_vscode_source(), "pollAllData")
        check = body.find("if (switchOutranksThisPoll()) return true")
        override = body.find("activeTaskId = activeTask.task_id")
        self.assertGreater(check, -1)
        self.assertGreater(override, check)
        self.assertIn("pollConfig(fetchOptions, switchOutranksThisPoll)", body)

    def test_the_config_is_checked_before_it_is_applied(self) -> None:
        body = _extract_function(_vscode_source(), "pollConfig")
        self.assertEqual(body.count("if (isOutranked && isOutranked()) return true"), 2)
        self.assertRegex(
            body,
            re.compile(
                r"const config = await response\.json\(\)\n\s+if \(isOutranked && isOutranked\(\)\) return true"
            ),
        )


if __name__ == "__main__":
    unittest.main()
