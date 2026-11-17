"""VS Code 面板不得再次提交已回答的任务。

Chromium 实测：回答后约一秒又对同一任务发 resubmit，服务端 ``409``。原因：
``fetchTaskDetailAsConfig`` 忽略状态，已完成任务被 ``tryFallback`` 当成活动任务；
``renderTaskTabs`` 在 ``activeTaskChanged`` 时跳过 ``pruneTaskLocalState``；
已完成任务的 ``remaining_time`` 为 0，标签倒计时立刻触发后台 resubmit。

锁定：已完成任务不作兜底配置；清理每次执行；后台作答仅针对仍打开的任务。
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


def _script(functions: tuple[str, ...], prelude: str, case_js: str, report: str) -> str:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in functions)
    return (
        "(async () => {\n"
        + prelude
        + "\n"
        + parts
        + "\n"
        + case_js
        + "\nfor (let i = 0; i < 50; i += 1) await Promise.resolve();"
        + "\nprocess.stdout.write(JSON.stringify("
        + report
        + "));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )


# The fallback config


DETAIL_PRELUDE = """
const SERVER_URL = 'http://server.invalid';
const POLL_CONFIG_TIMEOUT_MS = 5000;
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
let detailStatus = 'completed';
globalThis.fetch = async () => ({
  ok: true,
  json: async () => ({
    success: true,
    server_time: 1000,
    task: {
      task_id: 'A', status: detailStatus, prompt: 'question A', predefined_options: [],
      auto_resubmit_timeout: 240, remaining_time: 0, deadline: 1000,
    },
  }),
});
"""


def _detail(status: str) -> dict:
    script = _script(
        ("fetchTaskDetailAsConfig",),
        DETAIL_PRELUDE,
        f"detailStatus = {json.dumps(status)}; const config = await fetchTaskDetailAsConfig('A');",
        "{ config }",
    )
    return json.loads(_run_node(script))


# The task tabs


TABS_PRELUDE = """
let allTasks = [];
let lastTaskIds = new Set(['A']);
let hasInitializedTaskIdTracking = true;
let serverUnreachableBeforeTracking = false;
let activeTaskId = 'A';
let lastTasksHash = 'before';
let persisted = 0;
let tabCountdownTimers = { A: { totalSeconds: 240, remaining: 200 } };
let tabCountdownRemaining = { A: 200 };
let taskDeadlines = { A: 1000 };
let taskTextareaContents = { A: 'draft' };
let taskOptionsStates = {};
let taskOptionSets = {};
let taskImages = {};
let autoSubmitAttempted = {};
let pendingImageUploadCounts = {};
const container = { querySelectorAll() { return []; }, appendChild() {} };
const element = () => ({
  dataset: {},
  classList: { add() {}, toggle() {} },
  appendChild() {},
  addEventListener() {},
  setAttribute() {},
});
const document = {
  getElementById(id) { return id === 'tasksTabsContainer' || id === 'tasksTabsScroll' ? container : null; },
  createElement: element,
};
function notifyNewTasks() {}
function hideTabs() {}
function showTabs() {}
function clearAllTabCountdowns() { tabCountdownTimers = {}; tabCountdownRemaining = {}; }
function schedulePersistUiState() { persisted += 1; }
function rememberUnsentText() {}
function stopTabCountdownOf() {}
function stopSharedTabCountdownTickerIfIdle() {}
function log() {}
"""

TABS_FUNCTIONS = (
    "getTaskIdString",
    "getOpenTaskId",
    "pickOpenTaskId",
    "reconcileActiveTaskId",
    "getPendingImageUploadKey",
    "pruneTaskLocalState",
    "buildTaskTabsRenderState",
    "paintTabActive",
    "focusedTaskTabId",
    "restoreTaskTabFocus",
    "renderTaskTabs",
)


def _tabs(tasks_js: str) -> dict:
    script = _script(
        TABS_FUNCTIONS,
        TABS_PRELUDE,
        f"allTasks = {tasks_js}; renderTaskTabs();",
        "{ activeTaskId, persisted, timers: Object.keys(tabCountdownTimers),"
        " deadlines: Object.keys(taskDeadlines), drafts: Object.keys(taskTextareaContents) }",
    )
    return json.loads(_run_node(script))


# A tab countdown left behind


COUNTDOWN_PRELUDE = """
const requests = [];
let allTasks = [{ task_id: 'A', status: 'completed', prompt: 'question A' }];
let hasInitializedTaskIdTracking = true;
let activeTaskId = null;
let autoSubmitAttempted = {};
let submitBackoffUntilMs = 0;
let pendingImageUploadCounts = {};
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
let taskImages = {};
let tabCountdownTimers = { A: { totalSeconds: 240, remaining: 0, circumference: 56 } };
let tabCountdownRemaining = { A: 0 };
let taskDeadlines = { A: Date.now() / 1000 };
const SERVER_URL = 'http://server.invalid';
const SUBMIT_TIMEOUT_MS = 5000;
const SUPPORTED_IMAGE_TYPES = ['image/png', 'image/jpeg'];
const document = { hidden: false };
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
function log() {}
function stopSharedTabCountdownTickerIfIdle() {}
function renderTabCountdown() {}
function getAdjustedNowSeconds() { return Date.now() / 1000; }
function schedulePersistUiState() {}
function requestImmediateRefresh() {}
// the server has these tasks due.
async function askServerWhetherDue() { return { state: 'due' }; }
async function fetchFeedbackPrompts() { return { resubmit_prompt: 'RESUBMIT' }; }
globalThis.fetch = async (url, options) => {
  const entries = [];
  options.body.forEach((value, key) => { entries.push([key, typeof value === 'string' ? value : 'file']); });
  requests.push({ url, entries });
  return { ok: false, status: 409 };
};
"""

COUNTDOWN_FUNCTIONS = (
    "getTaskIdString",
    "getOpenTaskId",
    "isTaskStillOpenForLocalState",
    "getPendingImageUploadKey",
    "getPendingImageUploadCount",
    "dataURLtoBlob",
    "sanitizeFileName",
    "collectSavedOptionsForTask",
    "sendableSavedImages",
    "autoSubmitBackgroundTask",
    "answerTaskWhoseTabCountdownEnded",
    "computeTabCountdownRemaining",
    "tickTabCountdown",
)


def _countdown(case_js: str) -> dict:
    script = _script(
        COUNTDOWN_FUNCTIONS,
        COUNTDOWN_PRELUDE,
        case_js,
        "{ requests, timers: Object.keys(tabCountdownTimers) }",
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelLeavesAnAnsweredTaskAlone(unittest.TestCase):
    def test_an_answered_task_is_not_taken_as_the_fallback_config(self) -> None:
        self.assertEqual(_detail("completed"), {"config": None})

    def test_control_an_open_task_is_still_a_fallback_config(self) -> None:
        for status in ("pending", "active"):
            config = _detail(status)["config"]
            self.assertEqual(config["task_id"], "A", status)
            self.assertTrue(config["has_content"], status)

    def test_the_tabs_drop_an_answered_task_also_when_the_task_on_screen_changes(
        self,
    ) -> None:
        result = _tabs("[{ task_id: 'A', status: 'completed', prompt: 'question A' }]")
        self.assertIsNone(result["activeTaskId"])
        self.assertEqual(result["timers"], [])
        self.assertEqual(result["deadlines"], [])
        self.assertEqual(result["drafts"], [])
        self.assertEqual(result["persisted"], 1)

    def test_an_empty_list_drops_everything_also_when_the_task_on_screen_changes(
        self,
    ) -> None:
        result = _tabs("[]")
        self.assertIsNone(result["activeTaskId"])
        self.assertEqual(result["deadlines"], [])
        self.assertEqual(result["drafts"], [])
        self.assertEqual(result["persisted"], 1)

    def test_moving_to_the_next_task_drops_only_the_answered_one(self) -> None:
        result = _tabs(
            "(taskTextareaContents.B = 'draft B',"
            " [{ task_id: 'A', status: 'completed', prompt: 'question A' },"
            " { task_id: 'B', status: 'active', prompt: 'question B' }])"
        )
        self.assertEqual(result["activeTaskId"], "B")
        self.assertEqual(result["timers"], [])
        self.assertEqual(result["deadlines"], [])
        self.assertEqual(result["drafts"], ["B"])

    def test_a_countdown_left_for_an_answered_task_sends_nothing(self) -> None:
        result = _countdown("tickTabCountdown('A');")
        self.assertEqual(result["requests"], [])
        self.assertEqual(result["timers"], [])

    def test_control_a_countdown_of_an_open_task_still_answers_it(self) -> None:
        result = _countdown(
            "allTasks = [{ task_id: 'A', status: 'pending', prompt: 'question A' }];"
            " tickTabCountdown('A');"
        )
        self.assertEqual(
            result["requests"],
            [
                {
                    "url": "http://server.invalid/api/tasks/A/submit",
                    "entries": [
                        ["feedback_text", "RESUBMIT"],
                        ["selected_options", "[]"],
                        ["auto_resubmit", "1"],
                        ["task_id", "A"],
                    ],
                }
            ],
        )


if __name__ == "__main__":
    unittest.main()
