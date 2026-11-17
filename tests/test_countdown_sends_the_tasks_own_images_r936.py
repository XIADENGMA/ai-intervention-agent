"""倒计时到期：仅贴图也算回答，且只提交该任务自己的图片。

``collectImagesForTask`` 按任务取图；``submitTaskFeedback`` 只发传入图片，resubmit_prompt 不带图。
后台任务用 ``taskImages``，不用输入框全局 ``selectedImages``。VS Code 面板同样把可发送的 data URL 算作回答。
"""

from __future__ import annotations

import json
import unittest

from tests.test_auto_submit_recommended_options_r715 import (
    WEB_PRELUDE,
    _vscode_source,
)
from tests.test_auto_submit_untouched_recommendation_r924 import LIVE_DOM
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _poll_harness,
    _run_node,
)
from tests.test_multi_task_submit_images_index_loop_r575 import (
    _multi_task_harness,
)
from tests.test_multi_task_submit_images_index_loop_r575 import (
    _run_node as _run_node_json,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

IMAGES = """
submitTaskFeedback = async (taskId, text, options, images) => {
  submissions.push({ taskId, text, options, images: (images || []).map((image) => image.file.name) });
};
const image = (name) => ({ file: { name }, name });
"""


def _run_page(case_js: str) -> dict:
    return json.loads(
        _run_node(_poll_harness(WEB_PRELUDE + LIVE_DOM + IMAGES + case_js))
    )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePage(unittest.TestCase):
    def test_images_alone_are_an_answer(self) -> None:
        result = _run_page(
            """
            show('t1', ['A', 'B'], [false, true]);
            selectedImages = [image('shot.png')];
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "t1", "text": "", "options": [], "images": ["shot.png"]}],
        )
        self.assertEqual(result["promptsFetched"], 0)

    def test_text_and_images_go_together(self) -> None:
        result = _run_page(
            """
            show('t1', ['A'], [false], { value: 'look at this' });
            selectedImages = [image('shot.png')];
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [
                {
                    "taskId": "t1",
                    "text": "look at this",
                    "options": [],
                    "images": ["shot.png"],
                }
            ],
        )

    def test_nothing_at_all_still_gets_the_resubmit_prompt_without_images(
        self,
    ) -> None:
        result = _run_page(
            """
            show('t1', ['A'], [false]);
            selectedImages = [];
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "t1", "text": "RESUBMIT", "options": [], "images": []}],
        )

    def test_a_background_task_sends_its_own_images_not_the_composers(self) -> None:
        result = _run_page(
            """
            show('B', ['b0'], [false]);
            window.currentTasks = [{ task_id: 'A' }, { task_id: 'B' }];
            selectedImages = [image('for-B.png')];
            taskImages['A'] = [image('for-A.png')];
            await autoSubmitTask('A');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "A", "text": "", "options": [], "images": ["for-A.png"]}],
        )

    def test_a_background_task_with_nothing_never_takes_the_composers_images(
        self,
    ) -> None:
        result = _run_page(
            """
            show('B', ['b0'], [false]);
            window.currentTasks = [{ task_id: 'A' }, { task_id: 'B' }];
            selectedImages = [image('for-B.png')];
            await autoSubmitTask('A');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "A", "text": "RESUBMIT", "options": [], "images": []}],
        )

    def test_images_without_a_file_are_not_an_answer(self) -> None:
        result = _run_page(
            """
            show('t1', ['A'], [false]);
            selectedImages = [{ name: 'still-loading' }];
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "t1", "text": "RESUBMIT", "options": [], "images": []}],
        )


END_TO_END = """
fetchFeedbackPromptsFresh = async () => ({ resubmit_prompt: 'RESUBMIT' });
window.currentTasks = [{ task_id: 'A' }, { task_id: 'B' }];
activeTaskId = 'B';
selectedImages = [{ file: { name: 'for-B.png' } }];
"""


def _form_sent(case_js: str) -> list:
    script = _multi_task_harness(
        END_TO_END
        + case_js
        + """
        process.stdout.write(JSON.stringify({
          forms: window.__requests.map((request) => (request.entries || []).map((entry) => [
            entry[0],
            entry[1] && entry[1].name ? entry[1].name : entry[1],
          ])),
        }));
        """
    )
    return _run_node_json(script)["forms"]


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatTheRealSubmitSends(unittest.TestCase):
    def test_a_background_task_with_nothing_sends_the_prompt_without_the_composers_image(
        self,
    ) -> None:
        forms = _form_sent("await autoSubmitTask('A');")
        self.assertEqual(
            forms,
            [
                [
                    ["feedback_text", "RESUBMIT"],
                    ["selected_options", "[]"],
                    ["auto_resubmit", "1"],
                ]
            ],
        )

    def test_a_background_task_sends_its_own_image_only(self) -> None:
        forms = _form_sent(
            "taskImages['A'] = [{ file: { name: 'for-A.png' } }]; await autoSubmitTask('A');"
        )
        self.assertEqual(
            forms,
            [
                [
                    ["feedback_text", ""],
                    ["selected_options", "[]"],
                    ["image_0", "for-A.png"],
                ]
            ],
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
def test_submit_task_feedback_sends_only_the_images_it_is_given() -> None:
    script = _multi_task_harness(
        """
        selectedImages = [{ file: { name: 'composer.png' } }];
        await submitTaskFeedback('A', 'answer', [], [{ file: { name: 'own.png' } }]);
        process.stdout.write(JSON.stringify({
          entries: window.__requests[0].entries.map((entry) => [
            entry[0],
            entry[1] && entry[1].name ? entry[1].name : entry[1],
          ]),
        }));
        """
    )
    assert _run_node_json(script) == {
        "entries": [
            ["feedback_text", "answer"],
            ["selected_options", "[]"],
            ["image_0", "own.png"],
        ]
    }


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
