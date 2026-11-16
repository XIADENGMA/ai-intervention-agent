"""R936 回归护栏：倒计时到期时，贴了图片就是回答，而且只发这个任务自己的图片。

背景：

- 用户决定：只贴了图片、没输入文字、勾选也和推荐一样时，倒计时到期应该把图片发给 AI，而不是发
  resubmit_prompt。以前图片不算回答，AI 收到「请再调用一次」的提示，图片跟着这条提示一起过去。
- 网页上，``submitTaskFeedback`` 总是附上输入框里的图片（全局 ``selectedImages``），不管提交的是
  哪个任务。页面提交一个不在屏幕上的任务时（服务端在屏幕上的任务答完后轮到一个倒计时已经走完的
  任务，或者另一个客户端把它设为当前任务；倒计时在别的任务显示时走完，页面当时并不提交它），附上的
  是输入框里的图片：可能是用户为屏幕上那个任务贴的图，A 自己保存的图片（``taskImages``）却从来
  没发出去。真实浏览器里：A 贴了图、勾了 a1，B 在屏幕上时 A 的倒计时走完，B 答完后服务端轮到 A，
  页面替 A 提交：R928 发的是 resubmit_prompt 加 A 的图（图是碰巧赶上页面已经换回 A 的输入框），
  R929 之后同步提交，发的是 ``["a1"]``、没有图。

现在：

- 网页用 ``collectImagesForTask``：屏幕上的任务用输入框里的图片，后台任务用为它保存的图片；
  ``submitTaskFeedback`` 只发传给它的图片，resubmit_prompt 不带图片。
- 文字、和推荐不同的勾选、图片，有任何一样就是回答；只有图片时发空文字加图片。
- VS Code 面板（只替屏幕上的任务提交）同样把能发出去的图片（解得开的 data URL）算作回答。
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
// R951: no image is being processed here.
function getPendingImageUploadCount() { return 0; }
// R955: the server has these tasks due.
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
        self.assertIn("typed text and attached images are submitted", read("README.md"))
        self.assertIn("输入的文本和贴的图片", read("README.zh-CN.md"))


if __name__ == "__main__":
    unittest.main()
