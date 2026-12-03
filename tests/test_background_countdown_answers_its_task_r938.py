"""回归：后台任务倒计时归零时用已保存内容自动提交。

以前网页会 defer 到任务回到屏幕；面板标签倒计时归零只清计时器。

现在网页和面板都在后台倒计时归零时提交：文字、勾选、图片；无内容则 resubmit。

网页 ``tickTaskCountdown`` 归零时 ``autoSubmitTask``；``submitTaskFeedback`` 替后台提交时不抢焦点。
面板 ``autoSubmitBackgroundTask`` POST ``/api/tasks/<id>/submit``，404 不 fallback 到 ``/api/submit``。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

ROOT = Path(__file__).resolve().parents[1]


PANEL_PRELUDE = """
const requests = [];
let activeTaskId = 'B';
let autoSubmitAttempted = {};
let submitBackoffUntilMs = 0;
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
let taskImages = {};
let tabCountdownTimers = {};
let tabCountdownRemaining = {};
let taskDeadlines = {};
let promptsFetched = 0;
let persisted = 0;
const SERVER_URL = 'http://server.invalid';
const SUBMIT_TIMEOUT_MS = 5000;
const SUPPORTED_IMAGE_TYPES = ['image/png', 'image/jpeg'];
const document = { hidden: false };
function log() {}
function stopSharedTabCountdownTickerIfIdle() {}
function renderTabCountdown() {}
function getAdjustedNowSeconds() { return Date.now() / 1000; }
function schedulePersistUiState() { persisted += 1; }
function requestImmediateRefresh() {}
// no image is being processed here.
function getPendingImageUploadCount() { return 0; }
// the server has these tasks due.
async function askServerWhetherDue() { return { state: 'due' }; }
// the tasks here are still open.
function isTaskStillOpenForLocalState() { return true; }
async function fetchFeedbackPrompts() { promptsFetched += 1; return { resubmit_prompt: 'RESUBMIT' }; }
let replyStatus = 200;
globalThis.fetch = async (url, options) => {
  const entries = [];
  options.body.forEach((value, key) => {
    entries.push([key, typeof value === 'string' ? value : 'file:' + value.name]);
  });
  requests.push({ url, method: options.method, entries });
  return { ok: replyStatus >= 200 && replyStatus < 300, status: replyStatus };
};
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
async function settle() { for (let i = 0; i < 50; i += 1) await Promise.resolve(); }
const PNG = 'data:image/png;base64,' + Buffer.from('png-bytes').toString('base64');
function taskA(defaults) {
  rememberTaskOptionSet({ task_id: 'A', predefined_options: ['a0', 'a1'], predefined_options_defaults: defaults });
}
function expireTab(taskId) {
  tabCountdownTimers[taskId] = { totalSeconds: 240, remaining: 0, circumference: 1 };
  tickTabCountdown(taskId);
}
"""

PANEL_FUNCTIONS = (
    "computeTabCountdownRemaining",
    "tickTabCountdown",
    "forceUpdateAllTabCountdowns",
    "answerTaskWhoseTabCountdownEnded",
    "autoSubmitBackgroundTask",
    "collectSavedOptionsForTask",
    "sendableSavedImages",
    "dataURLtoBlob",
    "sanitizeFileName",
    "rememberTaskOptionSet",
)


def _panel(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in PANEL_FUNCTIONS)
    script = (
        "(async () => {\n"
        + PANEL_PRELUDE
        + "\n"
        + parts
        + "\n"
        + case_js
        + "\nawait settle();"
        + "\nprocess.stdout.write(JSON.stringify({ requests, promptsFetched, persisted,"
        + " saved: { text: 'A' in taskTextareaContents, ticks: 'A' in taskOptionsStates,"
        + " options: 'A' in taskOptionSets, images: 'A' in taskImages } }));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


A_URL = "http://server.invalid/api/tasks/A/submit"


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelTabCountdown(unittest.TestCase):
    def test_a_background_task_is_answered_with_what_was_saved_for_it(self) -> None:
        result = _panel(
            """
            taskA([true, false]);
            taskTextareaContents['A'] = 'answer for A';
            taskOptionsStates['A'] = { 0: false, 1: true };
            taskImages['A'] = [{ name: 'for-A.png', data: PNG }];
            expireTab('A');
            """
        )
        self.assertEqual(
            result["requests"],
            [
                {
                    "url": A_URL,
                    "method": "POST",
                    "entries": [
                        ["feedback_text", "answer for A"],
                        ["selected_options", '["a1"]'],
                        ["image_0", "file:for-A.png"],
                        ["task_id", "A"],
                    ],
                }
            ],
        )
        self.assertEqual(result["promptsFetched"], 0)
        self.assertEqual(
            result["saved"],
            {"text": False, "ticks": False, "options": False, "images": False},
        )
        self.assertEqual(result["persisted"], 1)

    def test_an_untouched_recommendation_and_nothing_else_gets_the_resubmit_prompt(
        self,
    ) -> None:
        result = _panel(
            """
            taskA([true, false]);
            taskOptionsStates['A'] = { 0: true, 1: false };
            taskImages['A'] = [{ name: 'broken', data: 'data:text/plain;base64,eA==' }];
            expireTab('A');
            """
        )
        self.assertEqual(
            [request["entries"] for request in result["requests"]],
            [
                [
                    ["feedback_text", "RESUBMIT"],
                    ["selected_options", "[]"],
                    ["auto_resubmit", "1"],
                    ["task_id", "A"],
                ]
            ],
        )
        self.assertEqual(result["promptsFetched"], 1)

    def test_a_countdown_found_expired_when_the_panel_shows_again_answers_too(
        self,
    ) -> None:
        result = _panel(
            """
            taskTextareaContents['A'] = 'answer for A';
            tabCountdownTimers['A'] = { totalSeconds: 240, remaining: 0, circumference: 1 };
            forceUpdateAllTabCountdowns();
            """
        )
        self.assertEqual([r["url"] for r in result["requests"]], [A_URL])

    def test_a_refusal_is_not_sent_to_the_task_on_screen_and_keeps_the_draft(
        self,
    ) -> None:
        result = _panel(
            """
            replyStatus = 404;
            taskTextareaContents['A'] = 'answer for A';
            expireTab('A');
            """
        )
        self.assertEqual([r["url"] for r in result["requests"]], [A_URL])
        self.assertEqual(result["saved"]["text"], True)

    def test_attempts_are_at_least_the_retry_interval_apart(self) -> None:
        result = _panel(
            """
            replyStatus = 500;
            taskTextareaContents['A'] = 'answer for A';
            expireTab('A');
            await settle();
            expireTab('A');
            await settle();
            autoSubmitAttempted['A'] -= 31 * 1000;
            expireTab('A');
            """
        )
        self.assertEqual([r["url"] for r in result["requests"]], [A_URL, A_URL])

    def test_control_the_task_on_screen_is_left_to_the_main_countdown(self) -> None:
        result = _panel(
            """
            taskTextareaContents['B'] = 'typed for B';
            expireTab('B');
            """
        )
        self.assertEqual(result["requests"], [])


PERSIST_PRELUDE = """
const vscode = {
  state: null,
  getState() { return this.state; },
  setState(next) { this.state = JSON.parse(JSON.stringify(next)); },
};
const UI_STATE_VERSION = 1;
const UI_STATE_SAVE_DEBOUNCE_MS = 250;
const UI_STATE_TEXT_LIMIT_CHARS = 200000;
const WEBVIEW_HELPERS = null;
function syncKeptImagesToHost() {}
let uiStateSaveTimer = null;
let activeTaskId = 'B';
let textareaManualRows = null;
let optionsManualHeight = null;
let optionsPinned = true;
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
const setTimeout = (fn) => { fn(); return 1; };
"""


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelRemembersWhatEachTaskAsked(unittest.TestCase):
    def test_option_sets_are_kept_across_a_reload_with_the_ticks_that_need_them(
        self,
    ) -> None:
        source = _vscode_source()
        parts = "\n\n".join(
            _extract_function(source, name)
            for name in (
                "safeGetUiState",
                "safeSetUiState",
                "trimTextareaContents",
                "optionSetsOfTasksWithSavedTicks",
                "rememberTaskOptionSet",
                "schedulePersistUiState",
                "restorePersistedUiState",
                "collectSavedOptionsForTask",
            )
        )
        script = (
            PERSIST_PRELUDE
            + parts
            + """
            rememberTaskOptionSet({ task_id: 'A', predefined_options: ['a0', 'a1'], predefined_options_defaults: [true, false] });
            rememberTaskOptionSet({ task_id: 'C', predefined_options: ['c0'], predefined_options_defaults: [false] });
            taskOptionsStates['A'] = { 0: false, 1: true };
            schedulePersistUiState();
            const kept = Object.keys(vscode.state.taskOptionSets);
            taskOptionSets = {};
            taskOptionsStates = {};
            restorePersistedUiState();
            process.stdout.write(JSON.stringify({ kept, answer: collectSavedOptionsForTask('A') }));
            """
        )
        self.assertEqual(
            json.loads(_run_node(script)), {"kept": ["A"], "answer": ["a1"]}
        )

    def test_what_a_task_asked_is_taken_from_the_config_that_is_shown(self) -> None:
        source = _vscode_source()
        script = (
            "let taskOptionSets = {};\n"
            + _extract_function(source, "rememberTaskOptionSet")
            + """
            rememberTaskOptionSet({ task_id: 'A', predefined_options: ['a0', 'a1', 'a2'], predefined_options_defaults: [true, 'yes'] });
            rememberTaskOptionSet({ task_id: 'B', predefined_options: ['b0'] });
            taskOptionSets['C'] = { options: ['old'], defaults: [false] };
            rememberTaskOptionSet({ task_id: 'C', predefined_options: [] });
            rememberTaskOptionSet({ predefined_options: ['no id'] });
            process.stdout.write(JSON.stringify(taskOptionSets));
            """
        )
        self.assertEqual(
            json.loads(_run_node(script)),
            {
                "A": {"options": ["a0", "a1", "a2"], "defaults": [True, False, False]},
                "B": {"options": ["b0"], "defaults": [False]},
            },
        )
        update_ui = _extract_function(source, "updateUI")
        self.assertIn(
            "currentConfig = config\n    rememberTaskOptionSet(config)", update_ui
        )


class TestTheGuidesSayABackgroundTaskIsAnswered(unittest.TestCase):
    def test_tool_reference_and_architecture(self) -> None:
        def read(name: str) -> str:
            return (ROOT / name).read_text(encoding="utf-8")

        self.assertIn(
            "one that ends while another question is on screen",
            read("docs/mcp_tools.md"),
        )
        self.assertIn("别的提问在屏幕上时走完的倒计时", read("docs/mcp_tools.zh-CN.md"))
        self.assertIn("A task not on screen is answered", read("docs/architecture.md"))
        self.assertIn("不在屏幕上的任务", read("docs/architecture.zh-CN.md"))


if __name__ == "__main__":
    unittest.main()
