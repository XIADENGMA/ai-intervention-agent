"""倒计时只发 resubmit prompt、任务已在别处回答时，不报“提交失败”。

两标签页同时到期作答时，后到方会拿 ``409 task_already_answered`` 并误报提交失败；纯 resubmit、无用户输入时不应如此。
现在此类 ``409`` 只记调试日志并刷新任务列表。带用户内容的倒计时被拒仍照常提示；其它 ``409``、其它失败、手动提交不变。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import textwrap
from pathlib import Path
from typing import Any

import pytest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _run_node as _run_node_text,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


ALREADY = "This question was already answered. Your reply was not sent."


def _extract_function(source: str, name: str, *, async_function: bool = False) -> str:
    marker = f"function {name}("
    start = source.index(marker)
    if source[max(0, start - 6) : start] == "async ":
        start -= 6
    brace = source.index("{", start)
    depth = 0
    for index in range(brace, len(source)):
        char = source[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"Could not extract {name}()")


def _run_node_json(script: str) -> dict[str, Any]:
    proc = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=30,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return json.loads(proc.stdout)


def _const_lines(source: str, *names: str) -> str:
    lines = []
    for name in names:
        found = re.search(rf"^\s*const {name} = [^\n]+$", source, re.MULTILINE)
        assert found, f"{name} is not declared in webview-ui.js"
        lines.append(found.group(0).strip())
    return "\n".join(lines)


PANEL_PRELUDE = """
const SERVER_URL = '';
const SUBMIT_TIMEOUT_MS = 20000;
const SUBMIT_BTN_SPINNER_HTML = '<span>Submitting</span>';
const SUBMIT_BTN_FALLBACK_HTML = '<span>Submit</span>';

const timers = [];
function setTimeout(fn, ms) {
  const timer = { fn, ms, cleared: false };
  timers.push(timer);
  return timer;
}
function clearTimeout(timer) {
  if (timer) timer.cleared = true;
}
class AbortController {
  constructor() { this.signal = { aborted: false }; }
  abort() { this.signal.aborted = true; }
}
class FormData {
  constructor() { this.entries = []; }
  append(key, value) { this.entries.push([key, String(value)]); }
}

const logs = [];
const toasts = [];
const calls = [];
const submitButton = { disabled: false, innerHTML: 'Submit', title: '' };
const textarea = { value: 'draft' };
const document = {
  getElementById(id) {
    if (id === 'submitBtn') return submitButton;
    if (id === 'feedbackText') return textarea;
    return null;
  },
  querySelectorAll() { return []; },
};
const vscode = { postMessage() {} };

let submitInFlight = false;
let submitBackoffUntilMs = 0;
let submitBackoffTimer = null;
let submitBtnDefaultHtml = 'Submit';
let currentConfig = null;
let activeTaskId = 'task-a';
let uploadedImages = [];
let taskTextareaContents = { 'task-a': 'draft' };
let taskOptionsStates = { 'task-a': ['A'] };
let taskImages = { 'task-a': ['image'] };

function stopCountdown() {}
function appendUploadedImagesToFormData() { return { appended: 0, dropped: 0 }; }
function renderUploadedImages() {}
function syncImagesToTaskCache() {}
function schedulePersistUiState() {}
function autoResizeFeedbackTextarea() {}
function showToast(message, options) { toasts.push({ message, options }); }
function t(key, params) { return params ? key + JSON.stringify(params) : key; }
function requestImmediateRefresh() {}
function log() {}
function logError(message) { logs.push(message); }
function applySubmitBackoffUi() {}

let queue = [];
function fetch(url) {
  calls.push(url);
  return Promise.resolve(queue.shift());
}
function makeResponse(status, body, extra) {
  return Object.assign(
    {
      ok: status >= 200 && status < 300,
      status,
      headers: { get() { return ''; } },
      json: async () => JSON.parse(body),
    },
    extra || {},
  );
}
"""


def _panel_source() -> str:
    source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
    return "\n".join(
        (
            _const_lines(
                source,
                "SUBMIT_FAILURE_BODY_WAIT_MS",
                "SUBMIT_FAILURE_REASON_MAX_CHARS",
            ),
            _extract_function(source, "isSubmitTargetStillCurrent"),
            _extract_function(source, "finishSuccessfulSubmit"),
            _extract_function(source, "readSubmitFailure", async_function=True),
            _extract_function(source, "submitWithData", async_function=True),
        )
    )


def _run_panel(case_js: str) -> Any:
    script = "\n".join(
        (
            PANEL_PRELUDE,
            _panel_source(),
            "(async () => {",
            textwrap.dedent(case_js),
            "})().catch((error) => {",
            "  console.error(error && error.stack ? error.stack : String(error));",
            "  process.exit(1);",
            "});",
        )
    )
    return _run_node_json(script)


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
// the server has these tasks due.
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
