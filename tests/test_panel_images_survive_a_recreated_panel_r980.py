"""VS Code 面板隐藏并重建后，各任务附加的图片仍在。

默认 ``retainContextWhenHidden`` 为 false 时 webview 会销毁；文字与勾选由 ``vscode.setState`` 恢复，
图片原先只留在面板内存里。扩展宿主按任务保存图片：面板 ``keepImages`` 交出变更，``restoreImages`` 在新
面板就绪时交还。宿主侧由 ``packages/vscode/test/host-kept-images.test.js`` 覆盖。

Node 测试运行 ``schedulePersistUiState`` 等真实函数：宿主交还前不发送；仅在图片变化时发送；交还时写回
任务与输入区；``syncImagesToTaskCache`` / ``finishSuccessfulSubmit`` 触发保存并分派 ``restoreKeptImages``。
"""

from __future__ import annotations

import base64
import json
import unittest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

FUNCTIONS = (
    "normalizeTaskImages",
    "safeSetUiState",
    "trimTextareaContents",
    "optionSetsOfTasksWithSavedTicks",
    "schedulePersistUiState",
    "keptImagesSnapshot",
    "keptImagesSignatureOf",
    "syncKeptImagesToHost",
    "restoreKeptImages",
    "syncImagesToTaskCache",
)

PRELUDE = """
const posted = [];
const vscode = { postMessage(m) { posted.push(JSON.parse(JSON.stringify(m))); }, setState() {} };
const timers = [];
function setTimeout(fn) { timers.push(fn); return timers.length; }
function flush() { while (timers.length) timers.shift()(); }
let taskImages = {};
let uploadedImages = [];
let currentConfig = null;
let activeTaskId = null;
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
let textareaManualRows = null;
let optionsManualHeight = null;
let optionsPinned = true;
let uiStateSaveTimer = null;
const UI_STATE_VERSION = 1;
const UI_STATE_SAVE_DEBOUNCE_MS = 250;
const UI_STATE_TEXT_LIMIT_CHARS = 200000;
let keptImagesReceived = false;
let keptImagesSignature = '';
let renders = 0;
function renderUploadedImages() { renders += 1; }
const img = tag => ({ name: tag + '.png', data: 'data:image/png;base64,' + Buffer.from('image ' + tag).toString('base64') });
const kept = () => posted.filter(m => m.type === 'keepImages').map(m => m.images);
function persist() { schedulePersistUiState(); flush(); }
"""


def _run(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in FUNCTIONS)
    script = "(() => {\n" + PRELUDE + "\n" + parts + "\n" + case_js + "\n})();"
    return json.loads(_run_node(script))


def _img(tag: str) -> dict:
    data = base64.b64encode(f"image {tag}".encode()).decode()
    return {"name": f"{tag}.png", "data": f"data:image/png;base64,{data}"}


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatThePanelSends(unittest.TestCase):
    def test_nothing_is_sent_before_the_host_hands_back_what_it_kept(self) -> None:
        result = _run(
            """
            persist();
            taskImages.t1 = [img('a')];
            persist();
            process.stdout.write(JSON.stringify({ kept: kept() }));
            """
        )
        self.assertEqual(result, {"kept": []})

    def test_after_that_only_changes_are_sent(self) -> None:
        result = _run(
            """
            restoreKeptImages({});
            flush();
            const afterRestore = kept().length;
            taskImages = { t1: [img('a')], t2: [img('b')] };
            persist();
            persist();
            taskImages.t2 = [];
            persist();
            process.stdout.write(JSON.stringify({ afterRestore, kept: kept() }));
            """
        )
        self.assertEqual(result["afterRestore"], 0)
        self.assertEqual(
            result["kept"],
            [{"t1": [_img("a")], "t2": [_img("b")]}, {"t1": [_img("a")]}],
        )

    def test_an_answered_task_leaves_the_host_too(self) -> None:
        result = _run(
            """
            restoreKeptImages({ t1: [img('a')] });
            flush();
            delete taskImages.t1;
            persist();
            process.stdout.write(JSON.stringify({ kept: kept() }));
            """
        )
        self.assertEqual(result, {"kept": [{}]})

    def test_adding_an_image_to_the_answer_box_reaches_the_host(self) -> None:
        result = _run(
            """
            restoreKeptImages({});
            flush();
            uploadedImages = [img('a')];
            syncImagesToTaskCache('t1');
            flush();
            process.stdout.write(JSON.stringify({ kept: kept() }));
            """
        )
        self.assertEqual(result, {"kept": [{"t1": [_img("a")]}]})


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatComesBack(unittest.TestCase):
    def test_the_images_return_to_their_tasks_and_to_the_answer_box(self) -> None:
        result = _run(
            """
            currentConfig = { task_id: 't1' };
            restoreKeptImages({ t1: [img('a')], t2: [img('b')] });
            flush();
            process.stdout.write(JSON.stringify({ taskImages, uploadedImages, renders, kept: kept() }));
            """
        )
        self.assertEqual(result["taskImages"], {"t1": [_img("a")], "t2": [_img("b")]})
        self.assertEqual(result["uploadedImages"], [_img("a")])
        self.assertEqual(result["renders"], 1)
        self.assertEqual(result["kept"], [], "what came back is not sent back")

    def test_what_the_panel_already_has_wins(self) -> None:
        result = _run(
            """
            currentConfig = { task_id: 't1' };
            taskImages.t1 = [img('new')];
            uploadedImages = [img('new')];
            restoreKeptImages({ t1: [img('old')] });
            flush();
            process.stdout.write(JSON.stringify({ taskImages, uploadedImages, renders, kept: kept() }));
            """
        )
        self.assertEqual(result["taskImages"], {"t1": [_img("new")]})
        self.assertEqual(result["uploadedImages"], [_img("new")])
        self.assertEqual(result["renders"], 0)
        self.assertEqual(result["kept"], [{"t1": [_img("new")]}])

    def test_a_task_not_on_screen_only_gets_its_cache(self) -> None:
        result = _run(
            """
            currentConfig = { task_id: 't2' };
            restoreKeptImages({ t1: [img('a')] });
            flush();
            process.stdout.write(JSON.stringify({ taskImages, uploadedImages, renders }));
            """
        )
        self.assertEqual(
            result,
            {"taskImages": {"t1": [_img("a")]}, "uploadedImages": [], "renders": 0},
        )

    def test_entries_that_are_not_images_are_ignored(self) -> None:
        result = _run(
            """
            restoreKeptImages({ t1: 'x', t2: [{ name: 'n' }, null], '': [img('a')] });
            flush();
            process.stdout.write(JSON.stringify({ taskImages, kept: kept() }));
            """
        )
        self.assertEqual(result, {"taskImages": {}, "kept": []})


class TestTheWiring(unittest.TestCase):
    def test_saving_hands_the_images_over_and_the_message_restores_them(self) -> None:
        source = _vscode_source()
        persist = _extract_function(source, "schedulePersistUiState")
        self.assertIn("syncKeptImagesToHost()", persist)
        self.assertIn(
            "schedulePersistUiState()",
            _extract_function(source, "syncImagesToTaskCache"),
        )
        self.assertIn(
            "schedulePersistUiState()",
            _extract_function(source, "finishSuccessfulSubmit"),
        )
        self.assertIn(
            "case 'restoreImages':\n        restoreKeptImages(message.images)", source
        )


if __name__ == "__main__":
    unittest.main()
