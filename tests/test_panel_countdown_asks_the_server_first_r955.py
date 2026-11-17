"""VS Code 面板倒计时归零时必须先问服务端，再决定是否自动作答。

面板隐藏时会停轮询并断开 SSE，但本地计时器仍走，可能与 Web UI 上延长后的剩余时间脱节。
归零时须 ``GET /api/tasks/<id>``：若服务端仍有剩余时间就重开倒计时；任务已结束、不存在或
倒计时已关则不提交；服务端确认到期才作答。拉取失败时沿用原先作答逻辑。主倒计时与后台
标签倒计时均适用；拉取期间若用户换了活动任务，主倒计时不应用输入框作答。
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
const submissions = [];
const requests = [];
const restarts = [];
const logs = [];
let refreshes = 0;
let lastCountdownTaskId = 'A';
let activeTaskId = 'A';
let autoSubmitAttempted = {};
let submitInFlight = false;
let submitBackoffUntilMs = 0;
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
let taskImages = {};
let taskDeadlines = {};
let currentConfig = { task_id: 'A', predefined_options: [], predefined_options_defaults: [] };
let uploadedImages = [];
const SUPPORTED_IMAGE_TYPES = ['image/png', 'image/jpeg'];
const SERVER_URL = 'http://server.invalid';
const SUBMIT_TIMEOUT_MS = 5000;
const POLL_CONFIG_TIMEOUT_MS = 6000;
const textarea = { value: '' };
const document = { getElementById(id) { return id === 'feedbackText' ? textarea : null; } };
const vscode = { postMessage() {} };
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
function log(message) { logs.push(String(message)); }
function stopCountdown() { lastCountdownTaskId = null; }
function requestImmediateRefresh() { refreshes += 1; }
function schedulePersistUiState() {}
function getPendingImageUploadCount() { return 0; }
function isTaskStillOpenForLocalState() { return true; }
function getAdjustedNowSeconds() { return 1000; }
function startCountdown(total, taskId, remaining) { restarts.push(['main', total, taskId, remaining]); lastCountdownTaskId = taskId; }
function startTabCountdown(taskId, total, remaining) { restarts.push(['tab', taskId, total, remaining]); }
async function fetchFeedbackPrompts() { return { resubmit_prompt: 'RESUBMIT' }; }
async function submitWithData(text, options, taskId) { submissions.push({ text, taskId }); return true; }
// What the server says about a task, and what happens while it is asked.
let onServer = { status: 404 };
let whileAsking = () => {};
globalThis.fetch = async (url, options) => {
  if (options && options.method === 'POST') {
    const entries = [];
    options.body.forEach((value, key) => { entries.push([key, String(value)]); });
    requests.push({ url, entries });
    return { ok: true, status: 200 };
  }
  whileAsking();
  if (onServer.throws) throw new TypeError('Failed to fetch');
  return {
    ok: onServer.status >= 200 && onServer.status < 300,
    status: onServer.status,
    json: async () => onServer.body,
  };
};
function task(status, total, remaining) {
  return { status: 200, body: { success: true, task: { task_id: 'A', status, auto_resubmit_timeout: total, remaining_time: remaining } } };
}
"""

FUNCTIONS = (
    "askServerWhetherDue",
    "collectTypedFeedbackForAutoSubmit",
    "collectSelectedOptionsForAutoSubmit",
    "dataURLtoBlob",
    "sanitizeFileName",
    "countSendableUploadedImages",
    "collectSavedOptionsForTask",
    "sendableSavedImages",
    "autoSubmitBackgroundTask",
    "autoSubmit",
)


def _run(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in FUNCTIONS)
    script = (
        "(async () => {\n"
        + PRELUDE
        + "\n"
        + parts
        + "\n"
        + case_js
        + "\nprocess.stdout.write(JSON.stringify({ submissions, requests, restarts, refreshes,"
        + " deadlines: taskDeadlines, attempted: Object.keys(autoSubmitAttempted), logs }));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheMainCountdown(unittest.TestCase):
    def test_a_deadline_moved_elsewhere_starts_the_countdown_again(self) -> None:
        result = _run("onServer = task('active', 20, 59); await autoSubmit();")
        self.assertEqual(result["submissions"], [])
        self.assertEqual(result["restarts"], [["main", 20, "A", 59]])
        self.assertEqual(result["deadlines"], {"A": 1059})
        self.assertEqual(result["attempted"], [])

    def test_a_task_answered_elsewhere_gets_nothing(self) -> None:
        result = _run("onServer = task('completed', 20, 0); await autoSubmit();")
        self.assertEqual(result["submissions"], [])
        self.assertEqual(result["restarts"], [])
        self.assertEqual(result["refreshes"], 1)

    def test_a_countdown_turned_off_elsewhere_gets_nothing(self) -> None:
        result = _run("onServer = task('active', 0, 0); await autoSubmit();")
        self.assertEqual(result["submissions"], [])

    def test_a_task_that_is_gone_gets_nothing(self) -> None:
        result = _run("onServer = { status: 404 }; await autoSubmit();")
        self.assertEqual(result["submissions"], [])

    def test_a_switch_while_the_server_is_asked_leaves_the_composer_alone(self) -> None:
        result = _run(
            "onServer = task('active', 20, 0);"
            " whileAsking = () => { activeTaskId = 'B'; textarea.value = 'B draft'; };"
            " await autoSubmit();"
        )
        self.assertEqual(result["submissions"], [])
        self.assertEqual(result["attempted"], [])

    def test_control_a_task_due_on_the_server_is_answered(self) -> None:
        result = _run("onServer = task('active', 20, 0); await autoSubmit();")
        self.assertEqual(result["submissions"], [{"text": "RESUBMIT", "taskId": "A"}])

    def test_control_when_the_server_cannot_be_asked_the_task_is_answered(
        self,
    ) -> None:
        result = _run("onServer = { throws: true }; await autoSubmit();")
        self.assertEqual(result["submissions"], [{"text": "RESUBMIT", "taskId": "A"}])


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheBackgroundCountdown(unittest.TestCase):
    def test_a_deadline_moved_elsewhere_starts_the_tab_countdown_again(self) -> None:
        result = _run(
            "activeTaskId = 'B'; onServer = task('pending', 20, 42);"
            " const answered = await autoSubmitBackgroundTask('A'); log('answered ' + answered);"
        )
        self.assertEqual(result["requests"], [])
        self.assertEqual(result["restarts"], [["tab", "A", 20, 42]])
        self.assertEqual(result["deadlines"], {"A": 1042})
        self.assertEqual(result["attempted"], [])
        self.assertIn("answered false", result["logs"])

    def test_a_task_answered_elsewhere_gets_nothing(self) -> None:
        result = _run(
            "activeTaskId = 'B'; onServer = task('completed', 20, 0);"
            " await autoSubmitBackgroundTask('A');"
        )
        self.assertEqual(result["requests"], [])

    def test_control_a_task_due_on_the_server_is_answered(self) -> None:
        result = _run(
            "activeTaskId = 'B'; onServer = task('pending', 20, 0);"
            " await autoSubmitBackgroundTask('A');"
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
