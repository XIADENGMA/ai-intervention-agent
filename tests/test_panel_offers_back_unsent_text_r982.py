"""R982 回归护栏：VS Code 面板和网页（R981）一样，保留在发出前关闭的问题里打的字，并提供“恢复”。

背景：问题可能在用户打字时关闭（倒计时关闭时 ``backend_max_wait`` 是硬上限、别的窗口回答了、服务端
重启）。面板随后在 ``pruneTaskLocalState`` 里删掉已关闭任务保存的文字，服务端返回空列表时直接清空
``taskTextareaContents``，下一个问题的配置到来时输入框换成那个问题的内容，打的字就没了。按用户的决定
（14A），面板在这两处清理之前，记下屏幕上那个问题输入框里的文字（面板自己发送答案时会清空输入框）或
后台问题保存的文字，屏幕上的优先，每个问题只提供一次；输入框在下一个问题的配置到来之前还留着关闭问题
的文字，所以提示条（``#unsentTextBar``，``role="status"``）和“恢复”都等到输入框属于别的问题时才起作用，
``updateUI`` 换问题后重新判断。“恢复”把文字放回输入框（已有内容时空一行接在后面）并触发 ``input``，
“忽略”丢弃。

这个模块在 Node 里运行面板的真实函数（``pruneTaskLocalState`` 及这些新函数），并检查接线、模板和三种
语言的文案。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

VSCODE = Path(__file__).resolve().parents[1] / "packages" / "vscode"

FUNCTIONS = (
    "composerTaskId",
    "rememberUnsentText",
    "unsentTextPreview",
    "renderUnsentTextBar",
    "restoreUnsentText",
    "dismissUnsentText",
    "getPendingImageUploadKey",
    "pruneTaskLocalState",
)

PRELUDE = """
const events = [];
let focused = 0;
let selection = null;
const elements = {
  feedbackText: {
    value: '',
    focus() { focused += 1; },
    setSelectionRange(start, end) { selection = [start, end]; },
    dispatchEvent(event) { events.push(event.type + (event.bubbles ? ':bubbles' : '')); return true; },
  },
  unsentTextBar: { hidden: true },
  unsentTextPreview: { textContent: '' },
};
const document = { getElementById: (id) => elements[id] || null };
class Event { constructor(type, init) { this.type = type; this.bubbles = !!(init && init.bubbles); } }
let currentConfig = null;
let tabCountdownTimers = {};
let tabCountdownRemaining = {};
let taskDeadlines = {};
let taskTextareaContents = {};
let taskOptionsStates = {};
let taskOptionSets = {};
let taskImages = {};
let autoSubmitAttempted = {};
let pendingImageUploadCounts = {};
let unsentText = '';
let unsentTextTaskId = '';
const offeredUnsentTaskIds = new Set();
function onScreen(taskId, text) {
  currentConfig = { task_id: taskId };
  elements.feedbackText.value = text;
}
function state() {
  return {
    unsentText,
    unsentTextTaskId,
    barHidden: elements.unsentTextBar.hidden,
    preview: elements.unsentTextPreview.textContent,
    box: elements.feedbackText.value,
    saved: { ...taskTextareaContents },
    events: events.slice(),
    focused,
    selection: selection && selection.slice(),
  };
}
"""


def _run(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in FUNCTIONS)
    return json.loads(_run_node(PRELUDE + parts + "\n" + case_js))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatIsKept(unittest.TestCase):
    def test_the_box_of_the_closed_question_is_kept_and_shown_once_the_next_one_is_on_screen(
        self,
    ) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            taskTextareaContents = { a: 'older' };
            pruneTaskLocalState(new Set(['b']));
            const meanwhile = state();
            onScreen('b', '');
            renderUnsentTextBar();
            process.stdout.write(JSON.stringify({ meanwhile, after: state() }));
            """
        )
        meanwhile = result["meanwhile"]
        self.assertEqual(
            meanwhile["unsentText"], "my long answer", "the box, not the older copy"
        )
        self.assertEqual(meanwhile["unsentTextTaskId"], "a")
        self.assertTrue(
            meanwhile["barHidden"], "the box still holds that question's text"
        )
        self.assertEqual(meanwhile["saved"], {})
        self.assertFalse(result["after"]["barHidden"])
        self.assertEqual(result["after"]["preview"], "my long answer")

    def test_a_background_question_gives_its_saved_text(self) -> None:
        result = _run(
            """
            onScreen('b', 'typing for b');
            taskTextareaContents = { a: 'saved for a', b: 'typing for b' };
            pruneTaskLocalState(new Set(['b']));
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "saved for a")
        self.assertFalse(result["barHidden"])
        self.assertEqual(result["box"], "typing for b")
        self.assertEqual(result["saved"], {"b": "typing for b"})

    def test_the_question_on_screen_wins(self) -> None:
        result = _run(
            """
            onScreen('a', 'on screen');
            taskTextareaContents = { c: 'background' };
            pruneTaskLocalState(new Set());
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "on screen")

    def test_each_question_is_offered_once(self) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            pruneTaskLocalState(new Set(['b']));
            dismissUnsentText();
            pruneTaskLocalState(new Set(['b']));
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "")
        self.assertTrue(result["barHidden"])

    def test_blank_text_and_an_open_question_keep_nothing(self) -> None:
        for case in (
            "onScreen('a', '  \\n '); pruneTaskLocalState(new Set());",
            "onScreen('a', 'still typing'); pruneTaskLocalState(new Set(['a']));",
        ):
            with self.subTest(case=case):
                result = _run(case + " process.stdout.write(JSON.stringify(state()));")
                self.assertEqual(result["unsentText"], "")
                self.assertTrue(result["barHidden"])


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestRestoreAndDismiss(unittest.TestCase):
    def test_restore_waits_for_the_next_question_then_fills_the_box(self) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            pruneTaskLocalState(new Set(['b']));
            restoreUnsentText();
            const tooEarly = state();
            onScreen('b', '');
            restoreUnsentText();
            process.stdout.write(JSON.stringify({ tooEarly, after: state() }));
            """
        )
        self.assertEqual(result["tooEarly"]["box"], "my long answer")
        self.assertEqual(result["tooEarly"]["events"], [])
        after = result["after"]
        self.assertEqual(after["box"], "my long answer")
        self.assertEqual(after["unsentText"], "")
        self.assertTrue(after["barHidden"])
        self.assertEqual(after["events"], ["input:bubbles"])
        self.assertEqual(after["focused"], 1)
        self.assertEqual(after["selection"], [14, 14])

    def test_restore_goes_after_what_was_typed_since(self) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            pruneTaskLocalState(new Set(['b']));
            onScreen('b', 'new start \\n');
            restoreUnsentText();
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["box"], "new start\n\nmy long answer")

    def test_dismiss_drops_the_text_and_leaves_the_box(self) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            pruneTaskLocalState(new Set(['b']));
            onScreen('b', 'other');
            dismissUnsentText();
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "")
        self.assertTrue(result["barHidden"])
        self.assertEqual(result["box"], "other")
        self.assertEqual(result["events"], [])
        self.assertEqual(result["focused"], 1)

    def test_the_preview_is_one_short_line(self) -> None:
        result = _run(
            """
            onScreen('a', '<b>first</b>\\n\\n  second ' + '😀'.repeat(100));
            pruneTaskLocalState(new Set());
            onScreen('b', '');
            renderUnsentTextBar();
            process.stdout.write(JSON.stringify(state()));
            """
        )
        preview = result["preview"]
        self.assertTrue(preview.startswith("<b>first</b> second 😀"))
        self.assertTrue(preview.endswith("…"))
        self.assertEqual(len(preview), 80)


class TestTheWiringMarkupAndText(unittest.TestCase):
    def test_the_text_is_kept_before_it_is_cleared(self) -> None:
        source = _vscode_source()
        prune = _extract_function(source, "pruneTaskLocalState")
        self.assertLess(
            prune.index("rememberUnsentText(taskId => !activeTaskIdSet.has(taskId))"),
            prune.index("delete taskTextareaContents[existingId]"),
        )
        empty_list = source.index(
            "      rememberUnsentText(() => true)\n      allTasks = []"
        )
        self.assertLess(
            empty_list, source.index("      taskTextareaContents = {}", empty_list)
        )
        update_ui = _extract_function(source, "updateUI")
        self.assertIn(
            "restoreLocalStateForTask(config.task_id)\n      renderUnsentTextBar()",
            update_ui,
        )
        self.assertIn(
            "unsentTextRestoreBtn.addEventListener('click', restoreUnsentText)", source
        )
        self.assertIn(
            "unsentTextDismissBtn.addEventListener('click', dismissUnsentText)", source
        )

    def test_the_bar_is_a_hidden_status_above_the_answer_box(self) -> None:
        template = (VSCODE / "webview.ts").read_text(encoding="utf-8")
        bar = re.search(
            r'<div class="unsent-text-bar" id="unsentTextBar"[^>]*>', template
        )
        assert bar is not None
        self.assertIn('role="status"', bar.group(0))
        self.assertIn(" hidden", bar.group(0))
        self.assertLess(
            template.index('id="unsentTextBar"'), template.index('id="feedbackText"')
        )
        for key in ("message", "restore", "dismiss"):
            self.assertIn(f'data-i18n="ui.unsentText.{key}"', template)

    def test_the_text_exists_in_three_languages_and_in_the_key_list(self) -> None:
        texts = {}
        for language in ("en", "zh-CN", "zh-TW"):
            data = json.loads(
                (VSCODE / "locales" / f"{language}.json").read_text(encoding="utf-8")
            )
            texts[language] = data["ui"]["unsentText"]
            for key in ("message", "restore", "dismiss"):
                with self.subTest(language=language, key=key):
                    self.assertTrue(texts[language][key].strip())
        self.assertNotEqual(texts["en"]["message"], texts["zh-CN"]["message"])
        keys = (VSCODE / "i18n-keys.d.ts").read_text(encoding="utf-8")
        for key in ("message", "restore", "dismiss"):
            self.assertIn(f'"ui.unsentText.{key}"', keys)


if __name__ == "__main__":
    unittest.main()
