"""倒计时自动提交时选项从哪里读、新任务从哪套勾选开始。

- 勾选与 AI 推荐完全一致视为未作答：无文字 → ``resubmit_prompt``，有文字 → 只发文字；
  与推荐有任何不同 → 发全部已勾选项（含推荐）和文字。
- 当前任务选项在屏上（``#options-container`` 的 ``renderedTaskId`` 一致）时 DOM 为真源：
  用户全取消 → 空数组，不得回落 AI 默认。
- 选项不在屏上：任务已存选择优先，其次 AI 推荐（未动过的推荐不算作答）。
- 仅同一任务重渲染时继承 DOM 勾选；换任务须从该任务 AI 推荐开始。
- 未动过的推荐不计作答，见 ``test_auto_submit_untouched_recommendation_r924.py``。
- ``taskUserOptionInteracted`` 已删除，两端不得再出现。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _vscode_source() -> str:
    return WEBVIEW_UI_JS.read_text(encoding="utf-8")


class TestSourceContract(unittest.TestCase):
    def test_vscode_auto_submit_has_no_interaction_guard(self) -> None:
        match = re.search(
            r"async function autoSubmit\(\) \{.*?\n  \}", _vscode_source(), re.DOTALL
        )
        self.assertIsNotNone(match)
        assert match is not None
        self.assertNotIn("nteract", match.group(0))
        self.assertIn("collectSelectedOptionsForAutoSubmit()", match.group(0))


VSCODE_PRELUDE = """
const submissions = [];
let promptsFetched = 0;
let lastCountdownTaskId = 't1';
let activeTaskId = 't1';
let autoSubmitAttempted = {};
let submitInFlight = false;
let submitBackoffUntilMs = 0;
let taskTextareaContents = {};
let currentConfig = {
  task_id: 't1',
  predefined_options: ['A', 'B', 'C'],
  predefined_options_defaults: [false, true, false],
};
const boxes = {
  'option-0': { checked: false },
  'option-1': { checked: false },
  'option-2': { checked: false },
};
const textarea = { value: '' };
// images in the composer count as an answer too; none here.
let uploadedImages = [];
const SUPPORTED_IMAGE_TYPES = ['image/png', 'image/jpeg'];
const document = {
  getElementById(id) {
    if (id === 'feedbackText') return textarea;
    return boxes[id] || null;
  },
};
const vscode = { postMessage() {} };
globalThis.setTimeout = () => 0;
function log() {}
function stopCountdown() {}
function requestImmediateRefresh() {}
// no image is being processed here.
function getPendingImageUploadCount() { return 0; }
// the server has these tasks due.
async function askServerWhetherDue() { return { state: 'due' }; }
async function submitWithData(text, options, taskId) {
  submissions.push({ text, options, taskId });
  return true;
}
async function fetchFeedbackPrompts() {
  promptsFetched += 1;
  return { resubmit_prompt: 'RESUBMIT' };
}
"""


def _run_vscode(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(
        _extract_function(source, name)
        for name in (
            "collectTypedFeedbackForAutoSubmit",
            "collectSelectedOptionsForAutoSubmit",
            "dataURLtoBlob",
            "countSendableUploadedImages",
            "autoSubmit",
        )
    )
    script = (
        "(async () => {\n"
        + VSCODE_PRELUDE
        + "\n"
        + parts
        + "\n"
        + case_js
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestVscodeAutoSubmitOptions(unittest.TestCase):
    def test_untouched_ai_recommendation_is_not_an_answer(self) -> None:
        result = _run_vscode(
            """
            boxes['option-1'].checked = true;
            await autoSubmit();
            process.stdout.write(JSON.stringify({ submissions, promptsFetched }));
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"text": "RESUBMIT", "options": [], "taskId": "t1"}],
        )
        self.assertEqual(result["promptsFetched"], 1)

    def test_nothing_typed_and_nothing_checked_falls_back_to_resubmit_prompt(
        self,
    ) -> None:
        result = _run_vscode(
            """
            await autoSubmit();
            process.stdout.write(JSON.stringify({ submissions, promptsFetched }));
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"text": "RESUBMIT", "options": [], "taskId": "t1"}],
        )
        self.assertEqual(result["promptsFetched"], 1)

    def test_typed_text_goes_alone_while_the_recommendation_is_untouched(
        self,
    ) -> None:
        result = _run_vscode(
            """
            textarea.value = 'hello';
            boxes['option-1'].checked = true;
            await autoSubmit();
            process.stdout.write(JSON.stringify({ submissions, promptsFetched }));
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"text": "hello", "options": [], "taskId": "t1"}],
        )
        self.assertEqual(result["promptsFetched"], 0)

    def test_typed_text_and_a_changed_selection_are_sent_together(self) -> None:
        result = _run_vscode(
            """
            textarea.value = 'hello';
            boxes['option-0'].checked = true;
            boxes['option-1'].checked = true;
            await autoSubmit();
            process.stdout.write(JSON.stringify({ submissions, promptsFetched }));
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"text": "hello", "options": ["A", "B"], "taskId": "t1"}],
        )
        self.assertEqual(result["promptsFetched"], 0)


if __name__ == "__main__":
    unittest.main()
