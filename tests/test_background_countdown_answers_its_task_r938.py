"""R938 回归护栏：后台任务的倒计时走完就用它保存的内容回答（用户决定）。

背景：

- 网页：别的任务在屏幕上时，倒计时走完的任务只记一条「deferring auto-submit」，等它回到屏幕上
  （用户切回去，或者服务端答完屏幕上的任务后轮到它）才提交；用户一直不切回去，AI 就一直等到
  后端超时。
- VS Code 面板：主倒计时只管屏幕上的任务，标签上的倒计时走完只删掉计时器，什么都不发。

用户决定（B）：网页和面板都改成后台任务的倒计时一归零就提交为它保存的内容：保存的文字、和推荐
不一样的勾选、它自己的图片；什么都没保存时发 resubmit prompt。

现在：

- 网页 ``tickTaskCountdown`` 归零时总是 ``autoSubmitTask``（屏幕上的任务正在输入时照旧先等）。
  ``submitTaskFeedback`` 替后台任务提交时不请求聚焦、不切到下一个任务，被拒绝或请求失败只记调试
  日志、不弹错误（没人在看这个任务）。
- 面板记住每个任务的选项与推荐（``rememberTaskOptionSet``，和保存的勾选一起持久化）。标签倒计时
  归零时 ``autoSubmitBackgroundTask`` 用该任务保存的内容直接 POST 到 ``/api/tasks/<id>/submit``：
  输入框、提交按钮和主倒计时都不动；404 不改投 ``/api/submit``（那会答到屏幕上的任务）；被拒绝
  只记日志，30 秒内不重复（下一次任务列表会把标签倒计时重新建起来，到时再试）。
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_countdown_sends_the_tasks_own_images_r936 import _run_page
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_multi_task_submit_images_index_loop_r575 import (
    _multi_task_harness,
)
from tests.test_multi_task_submit_images_index_loop_r575 import (
    _run_node as _run_node_json,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

ROOT = Path(__file__).resolve().parents[1]

EXPIRE = """
maybeAutoExtendCountdownForTyping = () => {};
function expire(taskId) {
  taskCountdowns[taskId] = { remaining: 1, timeout: 240, timer: TASK_COUNTDOWN_SHARED_TIMER_SENTINEL };
  tickTaskCountdown(taskId);
}
async function flush() { for (let i = 0; i < 50; i += 1) await Promise.resolve(); }
function twoTasksWithBOnScreen() {
  window.currentTasks = [{ task_id: 'A', status: 'pending' }, { task_id: 'B', status: 'active' }];
  rememberTaskOptionSet('A', ['a0', 'a1'], [true, false]);
  show('B', ['b0'], [false]);
  window.currentTasks = [{ task_id: 'A', status: 'pending' }, { task_id: 'B', status: 'active' }];
}
"""


def _page(case_js: str) -> dict:
    return _run_page(EXPIRE + case_js)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePageCountdown(unittest.TestCase):
    def test_a_background_task_is_answered_with_what_was_saved_for_it(self) -> None:
        result = _page(
            """
            twoTasksWithBOnScreen();
            taskTextareaContents['A'] = 'answer for A';
            taskOptionsStates['A'] = { 'option-1': true };
            taskImages['A'] = [image('for-A.png')];
            selectedImages = [image('for-B.png')];
            expire('A');
            await flush();
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [
                {
                    "taskId": "A",
                    "text": "answer for A",
                    "options": ["a1"],
                    "images": ["for-A.png"],
                }
            ],
        )

    def test_a_background_task_with_nothing_saved_gets_the_resubmit_prompt(
        self,
    ) -> None:
        result = _page(
            """
            twoTasksWithBOnScreen();
            selectedImages = [image('for-B.png')];
            expire('A');
            await flush();
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "A", "text": "RESUBMIT", "options": [], "images": []}],
        )
        self.assertEqual(result["promptsFetched"], 1)

    def test_an_untouched_recommendation_is_no_answer_in_the_background_either(
        self,
    ) -> None:
        result = _page(
            """
            twoTasksWithBOnScreen();
            taskTextareaContents['A'] = 'just text';
            taskOptionsStates['A'] = { 'option-0': true };
            expire('A');
            await flush();
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "A", "text": "just text", "options": [], "images": []}],
        )

    def test_typing_holds_only_the_task_on_screen(self) -> None:
        result = _page(
            """
            twoTasksWithBOnScreen();
            window.lastFeedbackTypingAtMs = Date.now();
            expire('B');
            expire('A');
            await flush();
            report();
            """
        )
        self.assertEqual([s["taskId"] for s in result["submissions"]], ["A"])

    def test_control_the_task_on_screen_is_still_answered(self) -> None:
        result = _page(
            """
            twoTasksWithBOnScreen();
            expire('B');
            await flush();
            report();
            """
        )
        self.assertEqual([s["taskId"] for s in result["submissions"]], ["B"])


SUBMIT_SETUP = """
window.currentTasks = [{ task_id: 'A' }, { task_id: 'C' }, { task_id: 'B' }];
_sseConnected = false;
const pending = [];
setTimeout = (fn) => { pending.push(fn); return 1; };
let refreshed = 0;
refreshTasksList = async () => { refreshed += 1; };
const switched = [];
switchTask = (id) => { switched.push(id); };
const statuses = [];
showStatus = (text, kind) => { statuses.push([text, kind]); };
t = (key) => key;
const errors = [];
console.error = (...args) => { errors.push(args.map(String).join(' ')); };
window.__aiiaFocusInputRequestAtMs = 0;
const accepted = async () => ({ ok: true, json: async () => ({ success: true }) });
"""


def _submit(case_js: str) -> dict:
    script = _multi_task_harness(
        SUBMIT_SETUP
        + case_js
        + """
        for (const fn of pending.splice(0)) await fn();
        process.stdout.write(JSON.stringify({
          focusRequested: window.__aiiaFocusInputRequestAtMs > 0,
          switched,
          refreshed,
          statuses: statuses.length,
          errors: errors.length,
        }));
        """
    )
    return _run_node_json(script)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePageSubmitOfABackgroundTask(unittest.TestCase):
    def test_an_answer_in_the_background_does_not_move_the_reviewer(self) -> None:
        self.assertEqual(
            _submit(
                "activeTaskId = 'B'; fetchWithTimeout = accepted;"
                " await submitTaskFeedback('A', 'answer', [], []);"
            ),
            {
                "focusRequested": False,
                "switched": [],
                "refreshed": 1,
                "statuses": 0,
                "errors": 0,
            },
        )

    def test_a_refusal_in_the_background_is_only_logged(self) -> None:
        self.assertEqual(
            _submit(
                "activeTaskId = 'B'; await submitTaskFeedback('A', 'answer', [], []);"
            ),
            {
                "focusRequested": False,
                "switched": [],
                "refreshed": 0,
                "statuses": 0,
                "errors": 0,
            },
        )

    def test_a_failed_request_in_the_background_is_only_logged(self) -> None:
        self.assertEqual(
            _submit(
                "activeTaskId = 'B';"
                " fetchWithTimeout = async () => { throw new Error('offline'); };"
                " await submitTaskFeedback('A', 'answer', [], []);"
            )["statuses"],
            0,
        )

    def test_control_an_answer_on_screen_still_moves_on_to_the_next_task(
        self,
    ) -> None:
        self.assertEqual(
            _submit(
                "activeTaskId = 'A'; fetchWithTimeout = accepted;"
                " await submitTaskFeedback('A', 'answer', [], []);"
            ),
            {
                "focusRequested": True,
                "switched": ["C"],
                "refreshed": 1,
                "statuses": 0,
                "errors": 0,
            },
        )

    def test_control_a_refusal_on_screen_is_still_shown(self) -> None:
        result = _submit(
            "activeTaskId = 'A'; await submitTaskFeedback('A', 'answer', [], []);"
        )
        self.assertEqual((result["statuses"], result["errors"]), (1, 1))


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
// R951: no image is being processed here.
function getPendingImageUploadCount() { return 0; }
// R955: the server has these tasks due.
async function askServerWhetherDue() { return { state: 'due' }; }
// R952: the tasks here are still open.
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
        self.assertIn("别的问题在屏幕上时走完的倒计时", read("docs/mcp_tools.zh-CN.md"))
        self.assertIn("a task not on screen is answered", read("docs/architecture.md"))
        self.assertIn("不在屏幕上的任务", read("docs/architecture.zh-CN.md"))


if __name__ == "__main__":
    unittest.main()
