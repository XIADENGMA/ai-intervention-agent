"""倒计时到期：仅贴图也算回答，且只提交该任务自己的图片。

``collectImagesForTask`` 按任务取图；``submitTaskFeedback`` 只发传入图片，resubmit_prompt 不带图。
后台任务用 ``taskImages``，不用输入框全局 ``selectedImages``。VS Code 面板同样把可发送的 data URL 算作回答。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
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

PANEL_PRELUDE = """
const submissions = [];
let promptsFetched = 0;
let lastCountdownTaskId = 't1';
let activeTaskId = 't1';
let autoSubmitAttempted = {};
let submitInFlight = false;
let submitBackoffUntilMs = 0;
let taskTextareaContents = {};
let currentConfig = { task_id: 't1', predefined_options: [], predefined_options_defaults: [] };
let uploadedImages = [];
const SUPPORTED_IMAGE_TYPES = ['image/png', 'image/jpeg'];
const textarea = { value: '' };
const document = { getElementById(id) { return id === 'feedbackText' ? textarea : null; } };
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
  submissions.push({ text, options, taskId, images: uploadedImages.length });
  return true;
}
async function fetchFeedbackPrompts() {
  promptsFetched += 1;
  return { resubmit_prompt: 'RESUBMIT' };
}
const PNG = 'data:image/png;base64,' + Buffer.from('png-bytes').toString('base64');
"""


def _run_panel(case_js: str) -> dict:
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
        + PANEL_PRELUDE
        + "\n"
        + parts
        + "\n"
        + case_js
        + "\nprocess.stdout.write(JSON.stringify({ submissions, promptsFetched }));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanel(unittest.TestCase):
    def test_images_alone_are_an_answer(self) -> None:
        result = _run_panel(
            "uploadedImages = [{ name: 'shot.png', data: PNG }]; await autoSubmit();"
        )
        self.assertEqual(
            result["submissions"],
            [{"text": "", "options": [], "taskId": "t1", "images": 1}],
        )
        self.assertEqual(result["promptsFetched"], 0)

    def test_an_image_that_does_not_decode_is_not_an_answer(self) -> None:
        result = _run_panel(
            "uploadedImages = [{ name: 'broken', data: 'data:text/plain;base64,eA==' }]; await autoSubmit();"
        )
        self.assertEqual(result["submissions"][0]["text"], "RESUBMIT")
        self.assertEqual(result["promptsFetched"], 1)


class TestTheGuidesSayImagesCount(unittest.TestCase):
    def test_tool_reference_architecture_and_readmes(self) -> None:
        from pathlib import Path

        root = Path(__file__).resolve().parents[1]

        def read(name: str) -> str:
            return (root / name).read_text(encoding="utf-8")

        self.assertIn("Images alone are an answer", read("docs/mcp_tools.md"))
        self.assertIn("只贴了图片也算回答", read("docs/mcp_tools.zh-CN.md"))
        self.assertIn("the images attached", read("docs/architecture.md"))
        self.assertIn("贴的图片", read("docs/architecture.zh-CN.md"))
        self.assertIn("sends your typed text and attached images", read("README.md"))
        self.assertIn("发送你输入的文字和贴的图片", read("README.zh-CN.md"))


if __name__ == "__main__":
    unittest.main()
