"""R951 回归护栏：VS Code 面板在图片还没处理完时不发答案。

背景：

- 面板的 ``processImages`` 先把粘贴或拖入的图片压缩成 data URL，**处理完**才把它放进输入框
  （``uploadedImages``）。处理期间只有 ``pendingImageUploadCounts`` 记着这张图，而它只用来
  判断数量上限。
- ``submitFeedback`` / ``autoSubmit`` / ``autoSubmitBackgroundTask`` 都只看输入框或为任务保存
  的图片。贴一张大截图后立刻按 Cmd+Enter，答案不带这张图发出去；图片处理完时任务已经回答
  了，``isTaskStillOpenForLocalState`` 为假，这张图被悄悄丢掉，agent 永远看不到它。倒计时
  在这期间归零，发出去的是 resubmit prompt 而不是这张图。

现在：

- 手动提交：当前任务还有图片在处理时不发，提示 ``ui.image.stillProcessing``；图片出现后再
  提交，答案带着它。
- 倒计时：先不发，也不占用 30 秒的重试间隔；下一次取配置重新开始倒计时，那时图片已在
  输入框里，答案就是这张图。
- 后台倒计时（R938）：同样先不发；下一次任务列表重新开始标签倒计时，图片已经保存给这个
  任务，答案带着它。
- 另一个任务的图片还在处理，不挡这个任务的答案。

测试从 ``webview-ui.js`` 里切出真实的函数在 Node 里运行；``submitWithData`` / ``fetch``
的替身在答案发出后把任务记为已回答，和服务端一样，所以旧代码上能看到图片被丢掉。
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

REPO_ROOT = Path(__file__).resolve().parents[1]
LOCALES = REPO_ROOT / "packages" / "vscode" / "locales"

PRELUDE = """
const submissions = [];
const requests = [];
const toasts = [];
const logs = [];
let lastCountdownTaskId = 'A';
let activeTaskId = 'A';
let autoSubmitAttempted = {};
let submitInFlight = false;
let submitBackoffUntilMs = 0;
let pendingImageUploadCounts = {};
let pendingInputFocusAtMs = 0;
let hasInitializedTaskIdTracking = true;
const openTasks = new Set(['A', 'B']);
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
let taskImages = {};
let currentConfig = { task_id: 'A', predefined_options: [], predefined_options_defaults: [] };
let uploadedImages = [];
const MAX_IMAGE_COUNT = 10;
const SUPPORTED_IMAGE_TYPES = ['image/png', 'image/jpeg'];
const SERVER_URL = 'http://server.invalid';
const SUBMIT_TIMEOUT_MS = 5000;
const PNG = 'data:image/png;base64,' + Buffer.from('png-bytes').toString('base64');
const textarea = { value: '' };
const document = { getElementById(id) { return id === 'feedbackText' ? textarea : null; } };
const vscode = { postMessage() {} };
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
function t(key) { return key; }
function log(message) { logs.push(String(message)); }
function logError() {}
function showToast(message) { toasts.push(message); }
function stopCountdown() {}
function requestImmediateRefresh() {}
function schedulePersistUiState() {}
function renderUploadedImages() {}
function getOpenTaskId(taskId) { return openTasks.has(taskId) ? taskId : null; }
// R955: the server has these tasks due.
async function askServerWhetherDue() { return { state: 'due' }; }
async function fetchFeedbackPrompts() { return { resubmit_prompt: 'RESUBMIT' }; }
// An answer that goes out completes its task, as the server does.
async function submitWithData(text, options, taskId) {
  const answered = taskId || (currentConfig && currentConfig.task_id) || activeTaskId;
  submissions.push({ text, options, taskId: answered, images: uploadedImages.map((image) => image.name) });
  openTasks.delete(answered);
  return true;
}
globalThis.fetch = async (url, options) => {
  const entries = [];
  options.body.forEach((value, key) => {
    entries.push([key, typeof value === 'string' ? value : 'file:' + value.name]);
  });
  requests.push({ url, entries });
  openTasks.delete(decodeURIComponent(url.split('/api/tasks/')[1].split('/')[0]));
  return { ok: true, status: 200 };
};
// The compression of a pasted image ends when the test says so.
const compressions = [];
function compressImageToDataURL(file) {
  return new Promise((resolve) => compressions.push(() => resolve({ name: file.name, data: PNG })));
}
async function settle() { for (let i = 0; i < 50; i += 1) await Promise.resolve(); }
async function finishCompression() { compressions.shift()(); await settle(); }
const SHOT = { name: 'shot.png', type: 'image/png' };
"""

FUNCTIONS = (
    "getImageUploadTargetImages",
    "getPendingImageUploadKey",
    "getPendingImageUploadCount",
    "incrementPendingImageUploadCount",
    "decrementPendingImageUploadCount",
    "isTaskStillOpenForLocalState",
    "normalizeTaskImages",
    "cacheImagesForTask",
    "syncImagesToTaskCache",
    "sanitizeFileName",
    "processImages",
    "collectTypedFeedbackForAutoSubmit",
    "collectSelectedOptionsForAutoSubmit",
    "dataURLtoBlob",
    "countSendableUploadedImages",
    "collectSavedOptionsForTask",
    "sendableSavedImages",
    "autoSubmitBackgroundTask",
    "autoSubmit",
    "submitFeedback",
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
        + "\nprocess.stdout.write(JSON.stringify({ submissions, requests, toasts, logs,"
        + " composer: uploadedImages.map((i) => i.name),"
        + " savedForA: (taskImages['A'] || []).map((i) => i.name),"
        + " stillOpen: [...openTasks] }));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelAnswerWaitsForItsImages(unittest.TestCase):
    def test_a_submit_while_the_pasted_image_is_processed_sends_it_once_it_is_there(
        self,
    ) -> None:
        result = _run(
            """
            textarea.value = 'look at this';
            const paste = processImages([SHOT]);
            await settle();
            await submitFeedback();
            await finishCompression();
            await paste;
            await submitFeedback();
            """
        )
        # the first press is told to wait; the second sends the text with the image
        self.assertEqual(result["toasts"], ["ui.image.stillProcessing"])
        self.assertEqual(
            result["submissions"],
            [
                {
                    "text": "look at this",
                    "options": [],
                    "taskId": "A",
                    "images": ["shot.png"],
                }
            ],
        )

    def test_a_countdown_that_ends_while_the_image_is_processed_sends_the_image(
        self,
    ) -> None:
        result = _run(
            """
            const paste = processImages([SHOT]);
            await settle();
            await autoSubmit();
            await finishCompression();
            await paste;
            // what the next config poll does: the countdown of A starts again and ends at once
            lastCountdownTaskId = 'A';
            await autoSubmit();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"text": "", "options": [], "taskId": "A", "images": ["shot.png"]}],
        )
        self.assertIn(
            "Auto-submit for A waits for an image still being processed",
            result["logs"],
        )

    def test_a_background_countdown_waits_for_the_image_of_its_task(self) -> None:
        result = _run(
            """
            const paste = processImages([SHOT]);
            await settle();
            // the reviewer moves to B while A's screenshot is processed
            activeTaskId = 'B';
            currentConfig = { task_id: 'B', predefined_options: [], predefined_options_defaults: [] };
            uploadedImages = [];
            const first = await autoSubmitBackgroundTask('A');
            await finishCompression();
            await paste;
            // the next task list starts A's tab countdown again
            const second = await autoSubmitBackgroundTask('A');
            log('results ' + first + ' ' + second);
            """
        )
        self.assertIn("results false true", result["logs"])
        self.assertEqual(
            result["requests"],
            [
                {
                    "url": "http://server.invalid/api/tasks/A/submit",
                    "entries": [
                        ["feedback_text", ""],
                        ["selected_options", "[]"],
                        ["image_0", "file:shot.png"],
                        ["task_id", "A"],
                    ],
                }
            ],
        )
        # B's composer is left alone
        self.assertEqual(result["composer"], [])
        self.assertEqual(result["stillOpen"], ["B"])

    def test_control_nothing_being_processed_sends_at_once(self) -> None:
        result = _run(
            """
            textarea.value = 'hello';
            await submitFeedback();
            """
        )
        self.assertEqual(result["toasts"], [])
        self.assertEqual(
            result["submissions"],
            [{"text": "hello", "options": [], "taskId": "A", "images": []}],
        )

    def test_control_an_image_processed_for_another_task_does_not_hold_this_one(
        self,
    ) -> None:
        result = _run(
            """
            activeTaskId = 'B';
            currentConfig = { task_id: 'B', predefined_options: [], predefined_options_defaults: [] };
            const paste = processImages([SHOT]);
            await settle();
            // back on A, whose own answer is ready
            activeTaskId = 'A';
            currentConfig = { task_id: 'A', predefined_options: [], predefined_options_defaults: [] };
            uploadedImages = [];
            textarea.value = 'for A';
            await submitFeedback();
            openTasks.add('A');
            lastCountdownTaskId = 'A';
            textarea.value = '';
            await autoSubmit();
            await finishCompression();
            await paste;
            """
        )
        self.assertEqual(result["toasts"], [])
        self.assertEqual(
            result["submissions"],
            [
                {"text": "for A", "options": [], "taskId": "A", "images": []},
                {"text": "RESUBMIT", "options": [], "taskId": "A", "images": []},
            ],
        )

    def test_the_message_exists_in_every_language(self) -> None:
        for name in ("en", "zh-CN", "zh-TW"):
            catalogue = json.loads((LOCALES / f"{name}.json").read_text("utf-8"))
            text = catalogue["ui"]["image"]["stillProcessing"]
            self.assertTrue(text.strip(), name)


if __name__ == "__main__":
    unittest.main()
