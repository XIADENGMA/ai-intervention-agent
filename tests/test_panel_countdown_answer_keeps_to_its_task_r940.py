"""VS Code 面板：resubmit 时若任务已切换，不得带上新任务输入框里的图片。

``autoSubmit`` 先 ``fetchFeedbackPrompts`` 再 ``submitWithData``。若在等待期间用户
切到另一任务，背景提交必须只用原任务保存的内容，不得 ``stopCountdown`` 或读取当前
``uploadedImages``。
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
let promptsFetched = 0;
let countdownStops = 0;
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
const SERVER_URL = 'http://server.invalid';
const SUBMIT_TIMEOUT_MS = 5000;
const PNG = 'data:image/png;base64,' + Buffer.from('png-bytes').toString('base64');
const textarea = { value: '' };
const document = { getElementById(id) { return id === 'feedbackText' ? textarea : null; } };
const vscode = { postMessage() {} };
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
function log() {}
function stopCountdown() { countdownStops += 1; }
function requestImmediateRefresh() {}
function schedulePersistUiState() {}
// no image is being processed here.
function getPendingImageUploadCount() { return 0; }
// the server has these tasks due.
async function askServerWhetherDue() { return { state: 'due' }; }
// the tasks here are still open.
function isTaskStillOpenForLocalState() { return true; }
async function submitWithData(text, options, taskId) {
  submissions.push({ text, options, taskId, images: uploadedImages.map((image) => image.name) });
  return true;
}
// What switchToTask does while the prompt is on its way: A's composer is saved (nothing in it),
// B's is restored with B's draft and image.
let switchDuringFetch = false;
async function fetchFeedbackPrompts() {
  promptsFetched += 1;
  if (switchDuringFetch) {
    switchDuringFetch = false;
    taskTextareaContents['A'] = '';
    taskImages['A'] = [];
    activeTaskId = 'B';
    uploadedImages = [{ name: 'for-B.png', data: PNG }];
    textarea.value = 'B draft';
  }
  return { resubmit_prompt: 'RESUBMIT' };
}
globalThis.fetch = async (url, options) => {
  const entries = [];
  options.body.forEach((value, key) => {
    entries.push([key, typeof value === 'string' ? value : 'file:' + value.name]);
  });
  requests.push({ url, entries });
  return { ok: true, status: 200 };
};
async function settle() { for (let i = 0; i < 50; i += 1) await Promise.resolve(); }
"""

FUNCTIONS = (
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
        + "\nawait settle();"
        + "\nprocess.stdout.write(JSON.stringify({ submissions, requests, countdownStops,"
        + " composer: { text: textarea.value, images: uploadedImages.map((i) => i.name) } }));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelCountdownAnswer(unittest.TestCase):
    def test_a_switch_while_the_prompt_is_fetched_lends_no_image_to_the_answer(
        self,
    ) -> None:
        result = _run("switchDuringFetch = true; await autoSubmit();")
        self.assertEqual(result["submissions"], [])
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
        # B's composer is left as it is, and only the countdown A ended was stopped
        self.assertEqual(
            result["composer"], {"text": "B draft", "images": ["for-B.png"]}
        )
        self.assertEqual(result["countdownStops"], 1)

    def test_control_without_a_switch_the_prompt_goes_out_as_before(self) -> None:
        result = _run("await autoSubmit();")
        self.assertEqual(
            result["submissions"],
            [{"text": "RESUBMIT", "options": [], "taskId": "A", "images": []}],
        )
        self.assertEqual(result["requests"], [])


if __name__ == "__main__":
    unittest.main()
