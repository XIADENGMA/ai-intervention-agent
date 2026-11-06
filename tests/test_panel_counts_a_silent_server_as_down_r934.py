"""R934 回归护栏：面板第一次读任务列表超时，和连不上一样算服务不可达。

背景：

R926 让面板在第一次读到任务列表之前若有过一次失败（连不上服务），把第一份列表里没完成的任务
当作新任务通知：这些任务是在没人听的时候来的。扩展宿主（R925）把「列表没按时应答」也算成服务不在；
面板却只认连接被拒绝。``pollAllData`` 的读取超时由它自己的计时器中止，抛出 ``AbortError``，
这条路径直接 ``return false``，什么也不记。

现在：中止时这一轮仍是当前一轮（``isCurrentPollRun()``），说明是它自己的超时，而不是被更新的
一轮或 ``stopPolling`` 取代；这时若还没读到过列表，就和连不上一样记下服务不可达。被取代的一轮、
已经读到过列表之后的超时都不记。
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
let hasInitializedTaskIdTracking = false;
let serverUnreachableBeforeTracking = false;
let activeTaskId = null;
let currentConfig = null;
const vscode = { postMessage() {} };
const document = { hidden: false };
function log() {}
function renderTaskTabs() { hasInitializedTaskIdTracking = true; }
function hideTabs() {}
function showNoContent() {}
function syncServerLanguage() {}
function updateServerStatus() {}
function requestImmediateRefresh() {}
async function pollConfig() { return true; }
function handleTasksPollFailure() {
  if (!hasInitializedTaskIdTracking) serverUnreachableBeforeTracking = true;
  return false;
}

const timers = [];
globalThis.setTimeout = (fn, delay) => { timers.push({ fn, delay, cleared: false }); return timers.length; };
globalThis.clearTimeout = (id) => { if (timers[id - 1]) timers[id - 1].cleared = true; };
function runTimers(delay) {
  for (const timer of timers.slice()) {
    if (!timer.cleared && timer.delay === delay) { timer.cleared = true; timer.fn(); }
  }
}

const requests = [];
globalThis.fetch = (url, options) => new Promise((resolve, reject) => {
  const signal = options && options.signal;
  const request = { url: String(url).replace(SERVER_URL, ''), resolve, reject };
  requests.push(request);
  if (signal) {
    signal.addEventListener('abort', () => {
      const error = new Error('aborted');
      error.name = 'AbortError';
      reject(error);
    });
  }
});
async function settle() {
  for (let i = 0; i < 40; i += 1) await Promise.resolve();
}
function report(extra) {
  process.stdout.write(JSON.stringify(Object.assign({ unreachable: serverUnreachableBeforeTracking }, extra || {})));
}
"""


def _run(case_js: str) -> dict:
    body = _extract_function(_vscode_source(), "pollAllData")
    script = (
        "(async () => {\n"
        + PRELUDE
        + "\n"
        + body
        + "\n"
        + case_js
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAFirstListThatDoesNotAnswer(unittest.TestCase):
    def test_a_first_list_that_times_out_counts_as_the_server_being_down(self) -> None:
        result = _run(
            """
            const poll = pollAllData('poll');
            runTimers(POLL_TASKS_TIMEOUT_MS);
            const answered = await poll;
            report({ answered });
            """
        )
        self.assertEqual(result, {"unreachable": True, "answered": False})

    def test_a_poll_that_stopPolling_cut_short_is_not_an_outage(self) -> None:
        result = _run(
            """
            const poll = pollAllData('poll');
            activePollingRunId = 0;
            pollAbortController.abort();
            await poll;
            report();
            """
        )
        self.assertEqual(result, {"unreachable": False})

    def test_a_config_timeout_after_the_list_was_read_is_not_an_outage(self) -> None:
        result = _run(
            """
            pollConfig = (options) => new Promise((resolve, reject) => {
              options.signal.addEventListener('abort', () => {
                const error = new Error('aborted');
                error.name = 'AbortError';
                reject(error);
              });
            });
            const poll = pollAllData('poll');
            requests[0].resolve({ ok: true, status: 200, json: async () => ({ success: true, tasks: [{ task_id: 'a', status: 'active' }] }) });
            await settle();
            runTimers(POLL_CONFIG_TIMEOUT_MS);
            await poll;
            report({ tracking: hasInitializedTaskIdTracking });
            """
        )
        self.assertEqual(result, {"unreachable": False, "tracking": True})

    def test_a_refused_connection_still_counts_as_before(self) -> None:
        result = _run(
            """
            const poll = pollAllData('poll');
            requests[0].reject(new TypeError('Failed to fetch'));
            await poll;
            report();
            """
        )
        self.assertEqual(result, {"unreachable": True})


class TestSourceContract(unittest.TestCase):
    def test_only_the_runs_own_timeout_marks_the_outage(self) -> None:
        body = _extract_function(_vscode_source(), "pollAllData")
        self.assertIn(
            "if (isCurrentPollRun() && !hasInitializedTaskIdTracking) {\n"
            "          serverUnreachableBeforeTracking = true",
            body,
        )


if __name__ == "__main__":
    unittest.main()
