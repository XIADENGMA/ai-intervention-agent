"""Countdown auto-submit and the VS Code panel must surface server refusal reasons.

Web UI: ``submitTaskFeedback`` matches manual submit error handling (status, then server
``message``). Panel: show server ``message`` for 409/413 instead of HTTP code only.
Tests run shipped JS in Node harnesses with realistic ``json()`` behavior.

The Rust cutover removed the Python code that this file tested. Only the VS Code panel checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import functools
import json
import re
import shutil
import subprocess
import textwrap
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
PANEL_LOCALES = REPO_ROOT / "packages" / "vscode" / "locales"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

# The two bodies that a failed request can carry when something in front of the server answers.
FLASK_403_PAGE = (
    "<!doctype html>\n<html lang=en>\n<title>403 Forbidden</title>\n"
    "<h1>Forbidden</h1>\n<p>You don&#39;t have the permission to access the "
    "requested resource.</p>\n"
)
PROXY_PAGE = "<html><body><h1>Bad Gateway</h1></body></html>"


def _extract_function(source: str, name: str, *, async_function: bool = False) -> str:
    """The text of one function of a script, from its head to the brace that closes it."""
    marker = f"{'async ' if async_function else ''}function {name}("
    start = source.index(marker)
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


def _run_node(script: str) -> dict[str, Any]:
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


ALREADY = "This question was already answered. Your reply was not sent."
TOO_LARGE = "The request is too large"

# (id, status, body, shown on the Web UI page, panel: ("reason", text) or ("status", n))
# A ``None`` page / panel entry means the case is not a refusal there.
Refusal = tuple[str, int, str, "str | None", "tuple[str, Any] | None"]
REFUSALS: list[Refusal] = [
    ("409-already-answered", 409, json.dumps({"success": False, "status": "error", "error": "task_already_answered", "message": ALREADY}), ALREADY, ("reason", ALREADY)),
    ("413-too-large", 413, json.dumps({"success": False, "status": "error", "error": "payload_too_large", "message": TOO_LARGE}), TOO_LARGE, ("reason", TOO_LARGE)),
    ("404-task-gone", 404, json.dumps({"success": False, "error": "任务不存在"}), "status.submitFailed", ("status", 404)),
    ("400-no-message", 400, json.dumps({"success": False, "error": "selected_options 必须是 JSON 数组"}), "status.submitFailed", ("status", 400)),
    ("500-json-without-message", 500, json.dumps({"success": False, "error": "服务器内部错误"}), "status.serviceUnavailable", ("status", 500)),
    ("503-json-with-message", 503, json.dumps({"success": False, "message": "upstream said no"}), "status.serviceOverloaded", ("reason", "upstream said no")),
    ("403-flask-html", 403, FLASK_403_PAGE, "status.unauthorized", ("status", 403)),
    ("401-empty", 401, "", "status.unauthorized", ("status", 401)),
    ("502-proxy-html", 502, PROXY_PAGE, "status.badGateway", ("status", 502)),
    ("503-plain-text", 503, "Service Unavailable", "status.serviceOverloaded", ("status", 503)),
    ("504-proxy-html", 504, PROXY_PAGE, "status.gatewayTimeout", ("status", 504)),
    ("409-html-from-a-proxy", 409, PROXY_PAGE, "status.submitFailed", ("status", 409)),
    ("409-message-is-not-text", 409, json.dumps({"success": False, "message": 5}), "status.submitFailed", ("status", 409)),
    ("409-json-null", 409, "null", "status.submitFailed", ("status", 409)),
    ("409-blank-message", 409, json.dumps({"success": False, "message": "   "}), None, ("status", 409)),
    ("409-message-at-the-limit", 409, json.dumps({"success": False, "message": "y" * 200}), None, ("reason", "y" * 200)),
    ("409-message-over-the-limit", 409, json.dumps({"success": False, "message": "y" * 201}), None, ("reason", "y" * 200 + "…")),
    ("409-long-message", 409, json.dumps({"success": False, "message": "x" * 500}), None, ("reason", "x" * 200 + "…")),
    ("409-message-with-padding", 409, json.dumps({"success": False, "message": "  " + ALREADY + " \n"}), None, ("reason", ALREADY)),
    ("200-html-is-an-error", 200, PROXY_PAGE, "status.serverResponseInvalid", None),
    ("200-says-no", 200, json.dumps({"success": False, "message": "refused"}), "refused", None),
]  # fmt: skip
PANEL_CASES = [case for case in REFUSALS if case[4] is not None]


def _const_lines(source: str, *names: str) -> str:
    lines = []
    for name in names:
        found = re.search(rf"^\s*const {name} = [^\n]+$", source, re.MULTILINE)
        assert found, f"{name} is not declared in webview-ui.js"
        lines.append(found.group(0).strip())
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# VS Code panel: submitWithData
# ---------------------------------------------------------------------------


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
    return _run_node(script)


@functools.cache
def _panel_outcomes() -> dict[str, Any]:
    cases = [{"id": c[0], "status": c[1], "body": c[2]} for c in PANEL_CASES]
    return _run_panel(
        f"""
        const cases = {json.dumps(cases)};
        const out = {{}};
        for (const c of cases) {{
          logs.length = 0;
          calls.length = 0;
          timers.length = 0;
          queue = [makeResponse(c.status, c.body)];
          // the route a task that is gone answers on; the panel then asks the old route, which refuses the same way
          if (c.status === 404) queue.push(makeResponse(c.status, c.body));
          const result = await submitWithData('Answer', ['A'], 'task-a');
          out[c.id] = {{
            result,
            logs: logs.slice(),
            calls: calls.slice(),
            draft: textarea.value,
            inFlight: submitInFlight,
            waitTimersLeftRunning: timers.filter((x) => x.ms === SUBMIT_FAILURE_BODY_WAIT_MS && !x.cleared).length,
          }};
        }}
        process.stdout.write(JSON.stringify(out));
        """
    )


def _expected_panel_log(how: tuple[str, Any]) -> str:
    kind, value = how
    if kind == "reason":
        return "ui.submit.failedReason" + json.dumps(
            {"reason": value}, ensure_ascii=False, separators=(",", ":")
        )
    return "ui.submit.failed" + json.dumps({"status": value}, separators=(",", ":"))


@needs_node
class TestPanelSubmit:
    @pytest.mark.parametrize(
        ("case_id", "how"),
        [(c[0], c[4]) for c in PANEL_CASES],
        ids=[c[0] for c in PANEL_CASES],
    )
    def test_the_message_names_the_reason_the_server_gives_or_else_the_status(
        self, case_id: str, how: tuple[str, Any]
    ) -> None:
        outcome = _panel_outcomes()[case_id]
        assert outcome["logs"] == [_expected_panel_log(how)]
        assert outcome["result"] is False

    @pytest.mark.parametrize(
        "case_id", [c[0] for c in PANEL_CASES], ids=[c[0] for c in PANEL_CASES]
    )
    def test_a_refused_submit_keeps_the_draft_and_frees_the_panel(
        self, case_id: str
    ) -> None:
        outcome = _panel_outcomes()[case_id]
        assert outcome["draft"] == "draft"
        assert outcome["inFlight"] is False

    @pytest.mark.parametrize(
        "case_id", [c[0] for c in PANEL_CASES], ids=[c[0] for c in PANEL_CASES]
    )
    def test_the_wait_for_the_body_is_never_left_running(self, case_id: str) -> None:
        assert _panel_outcomes()[case_id]["waitTimersLeftRunning"] == 0

    def test_a_task_the_server_cannot_find_is_asked_again_on_the_old_route(
        self,
    ) -> None:
        assert _panel_outcomes()["404-task-gone"]["calls"] == [
            "/api/tasks/task-a/submit",
            "/api/submit",
        ]

    def test_a_body_that_never_comes_does_not_hold_the_panel(self) -> None:
        result = _run_panel(
            """
            queue = [makeResponse(409, '', { json: () => new Promise(() => {}) })];
            const pending = submitWithData('Answer', ['A'], 'task-a');
            let settled = false;
            pending.then(() => { settled = true; });
            for (let i = 0; i < 30; i += 1) await Promise.resolve();
            const settledBeforeTheWaitEnds = settled;
            const wait = timers.find((x) => x.ms === SUBMIT_FAILURE_BODY_WAIT_MS);
            wait.fn();
            const outcome = await pending;
            process.stdout.write(JSON.stringify({
              settledBeforeTheWaitEnds,
              waitMs: wait.ms,
              outcome,
              logs,
              inFlight: submitInFlight,
              waitCleared: wait.cleared,
            }));
            """
        )
        assert result == {
            "settledBeforeTheWaitEnds": False,
            "waitMs": 1500,
            "outcome": False,
            "logs": ['ui.submit.failed{"status":409}'],
            "inFlight": False,
            "waitCleared": True,
        }

    def test_a_response_without_a_readable_body_says_the_status(self) -> None:
        result = _run_panel(
            """
            queue = [{ ok: false, status: 503, headers: { get() { return ''; } } }];
            const outcome = await submitWithData('Answer', ['A'], 'task-a');
            queue = [makeResponse(500, '', { json: () => { throw new Error('body already used'); } })];
            const second = await submitWithData('Answer', ['A'], 'task-a');
            const waitsBefore = timers.filter((x) => x.ms === SUBMIT_FAILURE_BODY_WAIT_MS).length;
            queue = [makeResponse(502, '', { json: () => Promise.reject(new Error('connection reset')) })];
            const third = await submitWithData('Answer', ['A'], 'task-a');
            const waitsAfter = timers.filter((x) => x.ms === SUBMIT_FAILURE_BODY_WAIT_MS);
            process.stdout.write(JSON.stringify({
              outcome, second, third, logs,
              waitsBefore,
              waitsAfter: waitsAfter.length,
              waitsLeftRunning: waitsAfter.filter((x) => !x.cleared).length,
            }));
            """
        )
        assert result == {
            "outcome": False,
            "second": False,
            "third": False,
            "logs": [
                'ui.submit.failed{"status":503}',
                'ui.submit.failed{"status":500}',
                'ui.submit.failed{"status":502}',
            ],
            # no body to read (or one that throws on the spot): no timer was started;
            # a body that fails later: the timer was started and released
            "waitsBefore": 0,
            "waitsAfter": 1,
            "waitsLeftRunning": 0,
        }

    def test_the_body_of_a_404_that_is_asked_again_is_not_read(self) -> None:
        result = _run_panel(
            """
            let reads = 0;
            queue = [
              makeResponse(404, '', { json: async () => { reads += 1; return { message: 'gone' }; } }),
              makeResponse(200, JSON.stringify({ success: true, message: 'ok' })),
            ];
            const outcome = await submitWithData('Answer', ['A'], 'task-a');
            process.stdout.write(JSON.stringify({
              outcome, reads, calls, logs,
              waits: timers.filter((x) => x.ms === SUBMIT_FAILURE_BODY_WAIT_MS).length,
            }));
            """
        )
        assert result == {
            "outcome": True,
            "reads": 0,
            "calls": ["/api/tasks/task-a/submit", "/api/submit"],
            "logs": [],
            "waits": 0,
        }

    def test_a_rate_limit_keeps_its_own_handling_and_never_reads_the_body(self) -> None:
        result = _run_panel(
            """
            let reads = 0;
            queue = [makeResponse(429, '', { json: async () => { reads += 1; return { message: 'slow down' }; } })];
            const outcome = await submitWithData('Answer', ['A'], 'task-a');
            process.stdout.write(JSON.stringify({
              outcome, reads, logs,
              toast: toasts.map((x) => x.message),
              backedOff: submitBackoffUntilMs > 0,
            }));
            """
        )
        assert result["outcome"] is False
        assert result["reads"] == 0
        assert result["logs"] == []
        assert result["toast"] == [
            'ui.submit.rateLimited429{"hint":"ui.submit.rateLimitHint{\\"seconds\\":15}"}'
        ]
        assert result["backedOff"] is True

    def test_an_answer_the_server_took_is_still_a_success(self) -> None:
        result = _run_panel(
            """
            queue = [makeResponse(200, JSON.stringify({ success: true, message: 'ok' }))];
            const outcome = await submitWithData('Answer', ['A'], 'task-a');
            process.stdout.write(JSON.stringify({ outcome, logs, draft: textarea.value }));
            """
        )
        assert result == {"outcome": True, "logs": [], "draft": ""}


@needs_node
class TestPanelHarness:
    def test_a_timer_runs_until_it_is_cleared(self) -> None:
        result = _run_panel(
            """
            const timer = setTimeout(() => {}, 5);
            const before = timer.cleared;
            clearTimeout(timer);
            process.stdout.write(JSON.stringify({ before, after: timer.cleared }));
            """
        )
        assert result == {"before": False, "after": True}


class TestPanelStrings:
    @pytest.mark.parametrize("lang", ["en", "zh-CN", "zh-TW"])
    def test_the_message_templates_carry_the_reason_and_the_status(
        self, lang: str
    ) -> None:
        submit = json.loads((PANEL_LOCALES / f"{lang}.json").read_text("utf-8"))["ui"][
            "submit"
        ]
        assert "{{reason}}" in submit["failedReason"]
        assert "{{status}}" not in submit["failedReason"]
        assert "{{status}}" in submit["failed"]
        assert "{{reason}}" not in submit["failed"]
