"""唯一一张图压缩失败时，不得提交空答案。

答案会等图片压缩；失败的图不会进 payload。若答案里只有这一张图（无文字、无勾选），
手动提交曾发出空内容，服务端仍当作有效答案（``request_holds_an_answer`` 只看字段是否存在）。
倒计时也会在等压缩前就按「有图」走「发答案」，失败后同样为空，本应变 resubmit prompt。

契约：手动提交在等压缩后若仍为空则提示「请输入反馈内容」且不提交；倒计时先等压缩再选答案或
resubmit prompt。
"""

from __future__ import annotations

import importlib.util
import json
import unittest
from collections.abc import Callable
from pathlib import Path

from tests.test_countdown_sends_the_tasks_own_images_r936 import _run_page
from tests.test_multi_task_poll_controller_lifecycle_r452 import _node_available

APP_SUBMIT_HARNESS = (
    Path(__file__).resolve().parent / "test_app_submit_feedback_stale_task_r452.py"
)


def _load_submit_harness() -> tuple[Callable[[str], str], Callable[[str], str]]:
    spec = importlib.util.spec_from_file_location(
        "app_submit_feedback_stale_task_harness_r948", APP_SUBMIT_HARNESS
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module._submit_harness, module._run_node


# the only image fails compression while the answer waits for it
DROP_THE_IMAGE = (
    "waitForImageProcessing = async (images) => new Array(images.length);\n"
)


def _manual(text: str) -> dict:
    submit_harness, run_node = _load_submit_harness()
    script = submit_harness(
        DROP_THE_IMAGE
        + f"""
        const submitButton = makeSubmitButton('Submit', false);
        elements['feedback-text'] = makeTextarea({json.dumps(text)});
        elements['submit-btn'] = submitButton;
        elements['options-container'] = makeOptionsContainer([]);
        window.activeTaskId = 'task-a';
        selectedImages = [{{ id: 'broken', file: 'broken.png' }}];
        fetchWithTimeout = async (url, options) => {{
          fetchCalls.push({{ url, entries: options.body.entries }});
          return {{ ok: true, json: async () => ({{ message: 'submitted' }}) }};
        }};
        await submitFeedback();
        process.stdout.write(JSON.stringify({{
          fetchCalls,
          statuses: statuses.map((s) => s.message),
          buttonFree: submitButton.disabled === false,
        }}));
        """
    )
    return json.loads(run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheManualSubmit(unittest.TestCase):
    def test_an_answer_the_wait_left_empty_is_not_sent(self) -> None:
        result = _manual("")
        self.assertEqual(result["fetchCalls"], [])
        self.assertIn("status.submitEmpty", result["statuses"])
        self.assertTrue(result["buttonFree"])

    def test_control_text_still_goes_out_without_the_image(self) -> None:
        result = _manual("see the log")
        self.assertEqual(
            [call["entries"] for call in result["fetchCalls"]],
            [[["feedback_text", "see the log"], ["selected_options", "[]"]]],
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheCountdown(unittest.TestCase):
    def test_only_a_failed_image_left_gets_the_resubmit_prompt(self) -> None:
        result = _run_page(
            DROP_THE_IMAGE
            + """
            show('t1', ['A'], [false]);
            selectedImages = [image('broken.png')];
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "t1", "text": "RESUBMIT", "options": [], "images": []}],
        )

    def test_control_an_image_processed_in_time_is_the_answer(self) -> None:
        result = _run_page(
            """
            waitForImageProcessing = async (images) => images;
            show('t1', ['A'], [false]);
            selectedImages = [image('shot.png')];
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "t1", "text": "", "options": [], "images": ["shot.png"]}],
        )


if __name__ == "__main__":
    unittest.main()
