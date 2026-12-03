"""反馈句随未答轮回数与任务类型变化。

配置 ``resubmit_followups``、``resubmit_mode``、``prompt_suffix_presets``：
未答 streak 决定复读句；倒计时自动提交须 ``auto_resubmit`` 标志，不能靠文本相等；
答案后缀按 ``loop_phase`` / ``header_label`` 匹配预设。

本文件锁：选句规则、配置模型与模板、MCP 读句流、submit 路由、页面与面板
``auto_resubmit=1`` 条件，以及 ``prompt_switching`` 导入时无 ``pydantic`` /
``server_config``。

The Rust cutover removed the Python code that this file tested. Only the template, the docs and the VS Code panel checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import tomllib
import unittest
from pathlib import Path
from typing import Any

import pytest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import _node_available
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _run_node as _run_node_text,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = ROOT / "config.toml.default"
DOCS = (ROOT / "docs" / "configuration.md", ROOT / "docs" / "configuration.zh-CN.md")


# ---------------------------------------------------------------------------
# B. the settings
# ---------------------------------------------------------------------------


class TestTheShippedTemplate:
    def feedback(self) -> dict[str, Any]:
        return tomllib.loads(TEMPLATE.read_text(encoding="utf-8"))["feedback"]

    def test_no_active_table_form_next_to_the_inline_default(self) -> None:
        # ``prompt_suffix_presets = []`` and ``[[feedback.prompt_suffix_presets]]`` in one file is a TOML
        # error (a key written twice) and takes the whole file down.
        active = [
            line
            for line in TEMPLATE.read_text(encoding="utf-8").splitlines()
            if line.startswith("[[feedback.prompt_suffix_presets")
        ]
        assert active == []


@pytest.mark.parametrize("doc", DOCS, ids=lambda path: path.name)
class TestTheDocs:
    def test_the_table_form_is_explained_and_the_inline_default_is_named(
        self, doc: Path
    ) -> None:
        text = doc.read_text(encoding="utf-8")
        assert "[[feedback.prompt_suffix_presets]]" in text
        assert "prompt_suffix_presets = []" in text


# ---------------------------------------------------------------------------
# E. the two clients
# ---------------------------------------------------------------------------


PANEL_PRELUDE = """
const requests = [];
let submitInFlight = false;
let submitBackoffUntilMs = 0;
let submitBtnDefaultHtml = '';
let currentConfig = { task_id: 'A' };
let activeTaskId = 'A';
const SERVER_URL = 'http://server.invalid';
const SUBMIT_TIMEOUT_MS = 5000;
const SUBMIT_BTN_SPINNER_HTML = '';
const SUBMIT_BTN_FALLBACK_HTML = '';
const document = { getElementById() { return null; } };
const vscode = { postMessage() {} };
function t(key) { return key; }
function log() {}
function logError() {}
function showToast() {}
function applySubmitBackoffUi() {}
function stopCountdown() {}
function requestImmediateRefresh() {}
function appendUploadedImagesToFormData() { return { appended: 0, dropped: 0 }; }
function renderUploadedImages() {}
function syncImagesToTaskCache() {}
function finishSuccessfulSubmit() { return true; }
async function readSubmitFailure() { return { reason: '', code: '' }; }
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
globalThis.fetch = async (url, options) => {
  const entries = [];
  options.body.forEach((value, key) => entries.push([key, String(value)]));
  requests.push({ url, entries });
  return { ok: true, status: 200 };
};
"""


def _panel_submit(case_js: str) -> list[dict[str, Any]]:
    source = _vscode_source()
    script = (
        "(async () => {\n"
        + PANEL_PRELUDE
        + "\n"
        + _extract_function(source, "submitWithData")
        + "\n"
        + case_js
        + "\nprocess.stdout.write(JSON.stringify(requests));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node_text(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelMarksOnlyTheResubmitPrompt(unittest.TestCase):
    def test_the_countdown_answer_is_marked(self) -> None:
        requests = _panel_submit("await submitWithData('RESUBMIT', [], 'A', true);")
        self.assertEqual(
            requests,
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

    def test_the_submit_button_is_never_marked_not_even_for_the_same_words(
        self,
    ) -> None:
        requests = _panel_submit(
            "await submitWithData('RESUBMIT', [], 'A'); await submitWithData('typed', ['a'], 'A', false);"
        )
        self.assertEqual(len(requests), 2)
        for request in requests:
            self.assertNotIn(
                "auto_resubmit", [entry[0] for entry in request["entries"]]
            )

    def test_only_the_countdown_passes_the_flag(self) -> None:
        source = _vscode_source()
        calls = re.findall(r"submitWithData\(([^)\n]*)\)", source)
        flagged = [call for call in calls if call.rstrip().endswith("true")]
        # One call site: the answer made of the fetched resubmit prompt (the Submit button and the typed
        # answer of a countdown never pass it).
        self.assertEqual(flagged, ["defaultMessage, [], taskId, true"], calls)
