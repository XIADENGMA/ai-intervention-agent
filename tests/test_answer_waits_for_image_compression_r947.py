"""R947 回归护栏：图片还没压缩完就提交，答案等它压缩完再发，不发原图。

背景：

- 网页贴图时 ``addImageToList`` 先把条目放进列表，再压缩；提交（手动的 ``submitFeedback``、倒计时的
  ``submitTaskFeedback``）直接用条目当时的 ``file``。压缩没完成时那还是原图：真实浏览器里贴一张
  6.4 MB 的图马上提交，服务端收到 6595 KB，压缩本来把图控制在 2 MB 以内（模型接口对单张图片有大小
  上限）。Retina 屏幕的整屏截图常有 5–10 MB，压缩要一两秒，贴完就按 Cmd+Enter 很常见。
- VS Code 面板先处理完图片才把它放进输入框，没有这个问题。

现在压缩中的条目记着它的压缩（``processing``，换任务时的拷贝也带着）；``waitForImageProcessing``
等这些压缩（最多 10 秒），再按 id 取当时的那份（R945 把压缩结果交给拷贝），删掉的、压缩失败的不发，
下标不变。手动提交在等之前就定下提交给哪个任务。新页面上同样的操作发出 637 KB。
"""

from __future__ import annotations

import importlib.util
import json
import unittest
from collections.abc import Callable
from pathlib import Path

from tests.test_image_upload_async_cancel_runtime_r452 import (
    _image_upload_harness,
    _node_available,
)
from tests.test_image_upload_async_cancel_runtime_r452 import (
    _run_node as _run_image_node,
)
from tests.test_multi_task_submit_images_index_loop_r575 import (
    _multi_task_harness,
)
from tests.test_multi_task_submit_images_index_loop_r575 import (
    _run_node as _run_page_node,
)

APP_SUBMIT_HARNESS = (
    Path(__file__).resolve().parent / "test_app_submit_feedback_stale_task_r452.py"
)


def _load_submit_harness() -> tuple[Callable[[str], str], Callable[[str], str]]:
    spec = importlib.util.spec_from_file_location(
        "app_submit_feedback_stale_task_harness_r947", APP_SUBMIT_HARNESS
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module._submit_harness, module._run_node


ADD = """
let resolveCompress;
let rejectCompress;
sandbox.__setCompressImage(() => new Promise((resolve, reject) => {
  resolveCompress = resolve;
  rejectCompress = reject;
}));
const pending = sandbox.__addImageToList(makeFile('big.png'));
sandbox.__flushRafs();
const wait = vm.runInContext('waitForImageProcessing', sandbox);
const compressed = { name: 'big-compressed.png', size: 300, type: 'image/png' };
function names(list) {
  return Array.from({ length: list.length }, (_, i) => (i in list && list[i] ? list[i].file.name : null));
}
"""


def _images(case_js: str) -> dict:
    return json.loads(_run_image_node(_image_upload_harness(ADD + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWaitingForTheCompression(unittest.TestCase):
    def test_the_answer_gets_the_compressed_file(self) -> None:
        result = _images(
            """
            const waiting = wait(vm.runInContext('selectedImages', sandbox));
            resolveCompress(compressed);
            const toSend = await waiting;
            await pending;
            process.stdout.write(JSON.stringify({ sent: names(toSend) }));
            """
        )
        self.assertEqual(result["sent"], ["big-compressed.png"])

    def test_an_image_that_could_not_be_processed_is_not_sent(self) -> None:
        result = _images(
            """
            const waiting = wait(vm.runInContext('selectedImages', sandbox));
            rejectCompress(new Error('decode failed'));
            const toSend = await waiting;
            await pending;
            process.stdout.write(JSON.stringify({ sent: names(toSend) }));
            """
        )
        self.assertEqual(result["sent"], [None])

    def test_a_compression_that_never_ends_lets_the_original_go_after_the_wait(
        self,
    ) -> None:
        result = _images(
            """
            sandbox.setTimeout = (fn) => { Promise.resolve().then(fn); return 1; };
            const toSend = await wait(vm.runInContext('selectedImages', sandbox), 5);
            process.stdout.write(JSON.stringify({ sent: names(toSend) }));
            """
        )
        self.assertEqual(result["sent"], ["big.png"])

    def test_control_nothing_to_wait_for_returns_the_same_list(self) -> None:
        result = _images(
            """
            resolveCompress(compressed);
            await pending;
            const listed = vm.runInContext('selectedImages', sandbox);
            const toSend = await wait(listed);
            process.stdout.write(JSON.stringify({ same: toSend === listed }));
            """
        )
        self.assertEqual(result, {"same": True})


WAIT_STUB = """
let finishCompression;
const compressing = new Promise((resolve) => { finishCompression = resolve; });
waitForImageProcessing = async (images) => {
  await compressing;
  return images.map((image) => Object.assign({}, image, { file: image.file + '-compressed' }));
};
"""


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheSubmitsWait(unittest.TestCase):
    def test_a_manual_submit_waits_and_keeps_its_task(self) -> None:
        submit_harness, run_node = _load_submit_harness()
        script = submit_harness(
            WAIT_STUB
            + """
            const textarea = makeTextarea('look');
            elements['feedback-text'] = textarea;
            elements['submit-btn'] = makeSubmitButton('Submit', false);
            elements['options-container'] = makeOptionsContainer([]);
            window.activeTaskId = 'task-a';
            selectedImages = [{ id: 'shot', file: 'shot.png' }];
            fetchWithTimeout = async (url, options) => {
              fetchCalls.push({ url, entries: options.body.entries });
              return { ok: true, json: async () => ({ message: 'submitted' }) };
            };
            const submitting = submitFeedback();
            await Promise.resolve();
            window.activeTaskId = 'task-b';  // a tab click while the image is being compressed
            finishCompression();
            await submitting;
            process.stdout.write(JSON.stringify({ fetchCalls }));
            """
        )
        result = json.loads(run_node(script))
        self.assertEqual(
            result["fetchCalls"],
            [
                {
                    "url": "/api/tasks/task-a/submit",
                    "entries": [
                        ["feedback_text", "look"],
                        ["selected_options", "[]"],
                        ["image_0", "shot.png-compressed"],
                    ],
                }
            ],
        )

    def test_a_countdown_answer_waits_too(self) -> None:
        script = _multi_task_harness(
            WAIT_STUB
            + """
            const answering = submitTaskFeedback('A', 'typed', [], [{ id: 'shot', file: 'shot.png' }]);
            finishCompression();
            await answering;
            process.stdout.write(JSON.stringify({
              entries: window.__requests[0].entries,
            }));
            """
        )
        self.assertEqual(
            _run_page_node(script)["entries"],
            [
                ["feedback_text", "typed"],
                ["selected_options", "[]"],
                ["image_0", "shot.png-compressed"],
            ],
        )


if __name__ == "__main__":
    unittest.main()
