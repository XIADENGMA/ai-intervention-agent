"""R954 回归护栏：倒计时只发 resubmit prompt、而任务已在别处回答时，不报“提交失败”。

背景（真实 Chromium，同一个页面开两个标签页、一个问题、倒计时走完、谁都没动）：两个标签页
在同一个截止时间各自作答，先到的那个拿到 ``200``，后到的拿到 ``409 task_already_answered``，
在它的界面上显示“提交失败：这个任务已经有答案了”并打一条 ``console.error``（三次里出现一次）。
网页和 VS Code 面板同时开着时也一样，面板弹出红色提示。R938 之后不在屏幕上的任务也由倒计时
回答，这个竞争对每个问题都存在。这个答案只是 resubmit prompt，用户什么都没留：答案已经从别处
到了，没有任何东西丢失，报错只是噪音。

现在倒计时发 resubmit prompt 时，这样的 ``409`` 只记一条调试日志（网页在 SSE 断开时顺便刷新
任务列表，面板请求一次刷新）。带着用户内容（文字、改过的勾选、图片）的倒计时答案被拒仍然照常
提示：那是用户的东西没有送到（R854）；``409`` 的别的原因、别的失败、手动提交都不变。
"""

from __future__ import annotations

import json

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _run_node as _run_node_text,
)
from tests.test_submit_failure_reason_shown_r854 import (
    ALREADY,
    _run_panel,
    _run_web,
    needs_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

ANSWERED_ELSEWHERE = json.dumps(
    {
        "success": False,
        "status": "error",
        "error": "task_already_answered",
        "message": ALREADY,
    }
)
OTHER_409 = json.dumps({"success": False, "message": "conflict"})


# --------------------------------------------------------------------------------------
# The page: autoSubmitTask -> submitTaskFeedback


def _page(typed: str, status: int, body: str) -> dict:
    return _run_web(
        f"""
        activeTaskId = 't1';
        window.currentTasks = [{{ task_id: 't1' }}];
        const typed = {{ value: {json.dumps(typed)} }};
        document.getElementById = (id) => (id === 'feedback-text' ? typed : null);
        const errors = [];
        console.error = (...args) => {{ errors.push(args.map(String).join(' ')); }};
        next = {{ status: {status}, body: {json.dumps(body)} }};
        await autoSubmitTask('t1');
        process.stdout.write(JSON.stringify({{ statuses, errors }}));
        """
    )


@needs_node
class TestThePage:
    def test_the_prompt_refused_because_the_task_was_answered_elsewhere_is_quiet(
        self,
    ) -> None:
        assert _page("", 409, ANSWERED_ELSEWHERE) == {"statuses": [], "errors": []}

    def test_control_an_answer_of_the_reviewers_refused_so_is_still_reported(
        self,
    ) -> None:
        result = _page("my answer", 409, ANSWERED_ELSEWHERE)
        assert result["statuses"] == [{"message": ALREADY, "type": "error"}]
        assert any("Submit task failed" in line for line in result["errors"])

    def test_control_another_conflict_is_still_reported(self) -> None:
        result = _page("", 409, OTHER_409)
        assert result["statuses"] == [{"message": "conflict", "type": "error"}]

    def test_control_another_failure_is_still_reported(self) -> None:
        result = _page("", 500, json.dumps({"success": False}))
        assert result["statuses"] != []


# --------------------------------------------------------------------------------------
# The panel: submitWithData, as autoSubmit calls it


def _panel(flag: bool, status: int, body: str) -> dict:
    return _run_panel(
        f"""
        const quiet = [];
        log = (message) => {{ quiet.push(String(message)); }};
        let refreshes = 0;
        requestImmediateRefresh = () => {{ refreshes += 1; }};
        queue = [makeResponse({status}, {json.dumps(body)})];
        const result = await submitWithData('RESUBMIT', [], 'task-a', {json.dumps(flag)});
        process.stdout.write(JSON.stringify({{ result, logs, toasts: toasts.map((x) => x.message), quiet, refreshes, draft: textarea.value }}));
        """
    )


@needs_node
class TestThePanel:
    def test_the_prompt_refused_because_the_task_was_answered_elsewhere_is_quiet(
        self,
    ) -> None:
        result = _panel(True, 409, ANSWERED_ELSEWHERE)
        assert result["result"] is False
        assert result["logs"] == []
        assert result["toasts"] == []
        assert result["quiet"] == [
            "Task task-a was answered elsewhere before its countdown"
        ]
        assert result["refreshes"] == 1

    def test_control_an_answer_of_the_reviewers_refused_so_is_still_reported(
        self,
    ) -> None:
        result = _panel(False, 409, ANSWERED_ELSEWHERE)
        assert result["logs"] == [
            "ui.submit.failedReason"
            + json.dumps({"reason": ALREADY}, ensure_ascii=False, separators=(",", ":"))
        ]

    def test_control_another_conflict_is_still_reported(self) -> None:
        result = _panel(True, 409, OTHER_409)
        assert result["logs"] == ['ui.submit.failedReason{"reason":"conflict"}']

    def test_control_another_failure_is_still_reported(self) -> None:
        result = _panel(True, 500, json.dumps({"success": False}))
        assert result["logs"] == ['ui.submit.failed{"status":500}']


# --------------------------------------------------------------------------------------
# The panel's countdown says that its answer is only the prompt


AUTO_PRELUDE = """
const calls = [];
let lastCountdownTaskId = 'A';
let activeTaskId = 'A';
let autoSubmitAttempted = {};
let submitInFlight = false;
let submitBackoffUntilMs = 0;
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
let taskImages = {};
let currentConfig = { task_id: 'A', predefined_options: [], predefined_options_defaults: [] };
let uploadedImages = [];
const SUPPORTED_IMAGE_TYPES = ['image/png', 'image/jpeg'];
const textarea = { value: '' };
const document = { getElementById(id) { return id === 'feedbackText' ? textarea : null; } };
const vscode = { postMessage() {} };
globalThis.setTimeout = () => 0;
function log() {}
function stopCountdown() {}
function requestImmediateRefresh() {}
function getPendingImageUploadCount() { return 0; }
// R955: the server has these tasks due.
async function askServerWhetherDue() { return { state: 'due' }; }
async function fetchFeedbackPrompts() { return { resubmit_prompt: 'RESUBMIT' }; }
async function submitWithData(...args) { calls.push(args); return false; }
"""

AUTO_FUNCTIONS = (
    "collectTypedFeedbackForAutoSubmit",
    "collectSelectedOptionsForAutoSubmit",
    "dataURLtoBlob",
    "countSendableUploadedImages",
    "autoSubmit",
)


def _auto(case_js: str) -> list:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in AUTO_FUNCTIONS)
    script = (
        "(async () => {\n"
        + AUTO_PRELUDE
        + parts
        + "\n"
        + case_js
        + "\nprocess.stdout.write(JSON.stringify(calls));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node_text(script))


@needs_node
class TestThePanelCountdown:
    def test_the_prompt_goes_out_marked_as_only_the_prompt(self) -> None:
        assert _auto("await autoSubmit();") == [["RESUBMIT", [], "A", True]]

    def test_control_what_the_reviewer_typed_goes_out_unmarked(self) -> None:
        assert _auto("textarea.value = 'typed'; await autoSubmit();") == [
            ["typed", [], "A"]
        ]
