"""R981 回归护栏：问题在文字发出前关闭时，网页保留这段文字，并在输入框上方提供“恢复”。

背景：问题可能在用户打字时关闭：倒计时关闭时 ``backend_max_wait`` 是硬上限，问题在别的窗口里被
回答了，服务端重启了。网页随后清空输入区（``setActiveTaskId`` → ``loadComposerOf`` →
``clearComposerInputs``），关闭任务保存的文字也被 ``clearTaskLocalState`` 删掉，打的字就没了；AI 通常
马上再问一次，用户只能重打。按用户的决定（14A），``updateTasksList`` 在清理已关闭的任务之前，把
屏幕上那个任务输入框里的文字（这一页自己发送答案时会清空输入框，所以还留着的文字没有从这里发出去）
或后台任务保存的文字记下来，屏幕上的优先；输入框上方出现一条提示（``#unsent-text-bar``，
``role="status"``），显示文字的单行预览，“恢复”把文字放回输入框（已有内容时空一行接在后面）并触发
``input``，“忽略”丢弃。

这个模块在 Node 里运行真实的 ``multi_task.js``（沿用 R452 的 ``_poll_harness``），用一个小的 DOM
模拟输入框和提示条，走真实的 ``updateTasksList``；另外检查模板、三种语言的文案和接线。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _poll_harness,
    _run_node,
)
from tests.test_multi_task_removed_tasks_loop_r602 import _extract_function_body

REPO_ROOT = Path(__file__).resolve().parents[1]
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
MULTI_TASK_JS = SRC / "static" / "js" / "multi_task.js"
WEB_UI_HTML = SRC / "templates" / "web_ui.html"
LOCALES = SRC / "static" / "locales"

DOM = """
const events = [];
let focused = 0;
let selection = null;
const handlers = {};
const elements = {
  'feedback-text': {
    value: '',
    focus() { focused += 1; },
    setSelectionRange(start, end) { selection = [start, end]; },
    dispatchEvent(event) { events.push(event.type + (event.bubbles ? ':bubbles' : '')); return true; },
  },
  'unsent-text-bar': { hidden: true },
  'unsent-text-preview': { textContent: '' },
  'unsent-text-restore-btn': { addEventListener(type, fn) { handlers[type + ':restore'] = fn; } },
  'unsent-text-dismiss-btn': { addEventListener(type, fn) { handlers[type + ':dismiss'] = fn; } },
};
document.getElementById = (id) => elements[id] || null;
Event = class { constructor(type, init) { this.type = type; this.bubbles = !!(init && init.bubbles); } };
renderTaskTabs = () => {};
tryApplyDeepLinkedTask = () => false;
loadTaskDetails = () => {};
function onScreen(taskId, text) {
  currentTasks = [{ task_id: taskId, status: 'active' }];
  window.currentTasks = currentTasks;
  activeTaskId = taskId;
  window.activeTaskId = taskId;
  elements['feedback-text'].value = text;
}
function state() {
  return {
    unsentText,
    barHidden: elements['unsent-text-bar'].hidden,
    preview: elements['unsent-text-preview'].textContent,
    box: elements['feedback-text'].value,
    events,
    focused,
    selection,
  };
}
"""


def _run(case_js: str) -> dict:
    return json.loads(_run_node(_poll_harness(DOM + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatIsKept(unittest.TestCase):
    def test_the_text_of_the_question_on_screen_is_kept_before_the_box_is_emptied(
        self,
    ) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            updateTasksList([]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "my long answer")
        self.assertFalse(result["barHidden"])
        self.assertEqual(result["preview"], "my long answer")
        self.assertEqual(
            result["box"], "", "the page still empties the box of the closed question"
        )

    def test_a_question_in_the_background_gives_its_saved_text(self) -> None:
        result = _run(
            """
            currentTasks = [{ task_id: 'a', status: 'pending' }, { task_id: 'b', status: 'active' }];
            window.currentTasks = currentTasks;
            activeTaskId = 'b';
            window.activeTaskId = 'b';
            elements['feedback-text'].value = 'typing for b';
            taskTextareaContents['a'] = 'saved for a';
            updateTasksList([{ task_id: 'b', status: 'active' }]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "saved for a")
        self.assertEqual(
            result["box"], "typing for b", "the question on screen is left alone"
        )

    def test_the_question_on_screen_wins_over_one_in_the_background(self) -> None:
        for listed in ("[]", "[{ task_id: 'a', status: 'completed' }]"):
            with self.subTest(closed_as=listed):
                result = _run(
                    f"""
                    currentTasks = [{{ task_id: 'c', status: 'pending' }}, {{ task_id: 'a', status: 'active' }}];
                    window.currentTasks = currentTasks;
                    activeTaskId = 'a';
                    window.activeTaskId = 'a';
                    elements['feedback-text'].value = 'on screen';
                    taskTextareaContents['c'] = 'background';
                    updateTasksList({listed});
                    process.stdout.write(JSON.stringify(state()));
                    """
                )
                self.assertEqual(result["unsentText"], "on screen")

    def test_nothing_typed_keeps_nothing(self) -> None:
        result = _run(
            """
            onScreen('a', '  \\n\\t ');
            updateTasksList([]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "")
        self.assertTrue(result["barHidden"])

    def test_a_question_that_stays_open_keeps_nothing(self) -> None:
        result = _run(
            """
            onScreen('a', 'still typing');
            updateTasksList([{ task_id: 'a', status: 'active' }]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "")
        self.assertEqual(result["box"], "still typing")


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestRestoreAndDismiss(unittest.TestCase):
    def test_restore_fills_an_empty_box(self) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            updateTasksList([]);
            bindUnsentTextBar();
            onScreen('b', '');
            handlers['click:restore']();
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["box"], "my long answer")
        self.assertEqual(result["unsentText"], "")
        self.assertTrue(result["barHidden"])
        self.assertEqual(result["events"], ["input:bubbles"])
        self.assertEqual(result["focused"], 1)
        self.assertEqual(result["selection"], [14, 14])

    def test_restore_goes_after_what_was_typed_since(self) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            updateTasksList([]);
            bindUnsentTextBar();
            onScreen('b', 'new start  \\n');
            handlers['click:restore']();
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["box"], "new start\n\nmy long answer")

    def test_dismiss_drops_the_text_and_leaves_the_box(self) -> None:
        result = _run(
            """
            onScreen('a', 'my long answer');
            updateTasksList([]);
            bindUnsentTextBar();
            onScreen('b', 'other');
            handlers['click:dismiss']();
            process.stdout.write(JSON.stringify(state()));
            """
        )
        self.assertEqual(result["unsentText"], "")
        self.assertTrue(result["barHidden"])
        self.assertEqual(result["box"], "other")
        self.assertEqual(result["events"], [])
        self.assertEqual(result["focused"], 1)

    def test_the_preview_is_one_short_line_of_plain_text(self) -> None:
        result = _run(
            """
            const long = '<b>first</b>\\n\\n  second ' + '😀'.repeat(100);
            onScreen('a', long);
            updateTasksList([]);
            process.stdout.write(JSON.stringify(state()));
            """
        )
        preview = result["preview"]
        self.assertTrue(preview.startswith("<b>first</b> second 😀"))
        self.assertTrue(preview.endswith("…"))
        self.assertEqual(len(preview), 80)
        self.assertNotIn("\n", preview)
        self.assertNotIn("\ufffd", preview)


class TestTheMarkupTextAndWiring(unittest.TestCase):
    def test_the_bar_is_a_hidden_status_above_the_answer_box(self) -> None:
        html = WEB_UI_HTML.read_text(encoding="utf-8")
        bar = re.search(r'<div id="unsent-text-bar"[^>]*>', html)
        assert bar is not None
        self.assertIn('role="status"', bar.group(0))
        self.assertIn(" hidden", bar.group(0))
        self.assertLess(
            html.index('id="unsent-text-bar"'),
            html.index('<div class="textarea-container">'),
        )
        for needle in (
            'id="unsent-text-preview"',
            'data-i18n="page.unsentText.message"',
            'id="unsent-text-restore-btn"',
            'data-i18n="page.unsentText.restore"',
            'id="unsent-text-dismiss-btn"',
            'data-i18n="page.unsentText.dismiss"',
        ):
            self.assertIn(needle, html)

    def test_the_text_exists_in_three_languages(self) -> None:
        texts = {}
        for language in ("en", "zh-CN", "zh-TW"):
            data = json.loads(
                (LOCALES / f"{language}.json").read_text(encoding="utf-8")
            )
            texts[language] = data["page"]["unsentText"]
            for key in ("message", "restore", "dismiss"):
                with self.subTest(language=language, key=key):
                    self.assertTrue(texts[language][key].strip())
        self.assertNotEqual(texts["en"]["message"], texts["zh-CN"]["message"])
        self.assertNotEqual(texts["zh-CN"]["message"], texts["zh-TW"]["message"])

    def test_the_text_is_kept_before_the_closed_tasks_are_cleared(self) -> None:
        source = MULTI_TASK_JS.read_text(encoding="utf-8")
        body = _extract_function_body(source, "updateTasksList")
        self.assertLess(
            body.index("rememberUnsentText(removedTasks, completedTaskIds);"),
            body.index("clearTaskLocalState("),
        )
        self.assertIn(
            "bindUnsentTextBar();",
            _extract_function_body(source, "initMultiTaskSupport"),
        )


if __name__ == "__main__":
    unittest.main()
