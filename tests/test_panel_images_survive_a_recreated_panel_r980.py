"""R980 回归护栏：VS Code 面板被隐藏、重建之后，各任务附加的图片还在。

背景：面板默认不保留隐藏时的 webview（``retainContextWhenHidden`` 为 false），VS Code 隐藏面板时会
销毁它，再次显示时重新创建。文字和勾选靠 ``vscode.setState`` 保存，回来时都在；图片只在面板的内存
（``taskImages`` / ``uploadedImages``）里，切到别的视图再回来，附加的截图就没了，而界面上没有任何提示。
按用户的决定（13A），图片由扩展宿主按任务保存在内存里：面板在每次保存界面状态时，把各任务的图片
（指纹变了才发）交给宿主（``keepImages``）；新面板报告就绪时，宿主把保存的图片还回去
（``restoreImages``），面板放回 ``taskImages``，正在显示的任务还没有图片时直接放回输入区。宿主那一侧
（校验、上限、重建后交还）由 ``packages/vscode/test/host-kept-images.test.js`` 在 VS Code 里运行验证。

这个模块在 Node 里运行面板的真实函数（``schedulePersistUiState`` 及这些新函数），锁定：宿主交还之前
不发送（否则新面板空的起始状态会把宿主保存的图片清掉）；之后只在图片变化时发送，答完的任务随之去掉；
交还的图片放回各任务和输入区，面板已有的图片优先，格式不对的条目被忽略；以及几处接线：增删图片
（``syncImagesToTaskCache``）和提交成功（``finishSuccessfulSubmit``）会触发保存，消息分派到
``restoreKeptImages``。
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
