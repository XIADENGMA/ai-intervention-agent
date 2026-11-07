"""R943 回归护栏：按一次提交只发一次，按住不放也不会把下一个任务的草稿发出去。

背景：

- 网页的 Cmd/Ctrl+Enter 由 ``app.js`` 的 ``handleGlobalKeydown`` 直接调用 ``submitFeedback()``，
  不看提交按钮的状态（按钮在提交途中是禁用的，鼠标点不了第二次）。真实浏览器里两次按键隔 50 ms：
  同一个任务发了两次，先 200 后 409，页面先说「反馈已提交」，紧接着报错「这个任务已经被回答过了，
  这次的答案没有发送」。
- 按住不放时键盘会自动重复（``event.repeat``）。答案发出去、按钮恢复、页面换到下一个任务并把
  焦点给它的输入框（R692）之后，重复的按键会把下一个任务保存的草稿也发出去。``keyboard-shortcuts.js``
  的提交快捷键、Enter 提交模式（``feedback_submit_mode.js``）和 VS Code 面板的 Cmd/Ctrl+Enter 都一样。

现在 ``submitFeedback`` 在提交按钮禁用（答案在路上）时直接返回；四处提交按键都不理会自动重复
（Enter 模式照旧拦住默认行为，不插入换行）。
"""

from __future__ import annotations

import importlib.util
import json
import shutil
import textwrap
from collections.abc import Callable
from pathlib import Path

import pytest

from tests.test_feedback_submit_mode_runtime_r452 import _run_node as _run_mode
from tests.test_feedback_submit_mode_runtime_r452 import _submit_mode_harness
from tests.test_keyboard_shortcuts_tab_native_r733 import _harness as _shortcuts_harness
from tests.test_keyboard_shortcuts_tab_native_r733 import _run_node as _run_shortcuts
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"
PANEL_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
APP_SUBMIT_HARNESS = REPO_ROOT / "tests" / "test_app_submit_feedback_stale_task_r452.py"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def _load_submit_harness() -> tuple[Callable[[str], str], Callable[[str], str]]:
    spec = importlib.util.spec_from_file_location(
        "app_submit_feedback_stale_task_harness_r943", APP_SUBMIT_HARNESS
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module._submit_harness, module._run_node


PAGE = """
const textarea = makeTextarea('Done');
const submitButton = makeSubmitButton('Submit', __DISABLED__);
currentCheckboxes = [];
elements['feedback-text'] = textarea;
elements['submit-btn'] = submitButton;
elements['options-container'] = makeOptionsContainer(currentCheckboxes);
window.activeTaskId = 'task-a';
let release = null;
fetchWithTimeout = (url) => {
  fetchCalls.push({ url });
  return new Promise((resolve) => {
    release = () => resolve({ ok: true, json: async () => ({ message: 'submitted' }) });
  });
};
"""


@needs_node
def test_a_submit_on_its_way_is_not_sent_again() -> None:
    submit_harness, run_node = _load_submit_harness()
    script = submit_harness(
        PAGE.replace("__DISABLED__", "false")
        + """
        const first = submitFeedback();
        await Promise.resolve();
        await submitFeedback();
        release();
        await first;
        process.stdout.write(JSON.stringify({ fetchCalls, statuses }));
        """
    )
    result = json.loads(run_node(script))
    assert result["fetchCalls"] == [{"url": "/api/tasks/task-a/submit"}]
    assert [s["type"] for s in result["statuses"]] == ["success"]


@needs_node
def test_control_a_submit_with_the_button_free_goes_out() -> None:
    submit_harness, run_node = _load_submit_harness()
    script = submit_harness(
        PAGE.replace("__DISABLED__", "false")
        + """
        const first = submitFeedback();
        await Promise.resolve();
        release();
        await first;
        process.stdout.write(JSON.stringify({ fetchCalls }));
        """
    )
    assert json.loads(run_node(script))["fetchCalls"] == [
        {"url": "/api/tasks/task-a/submit"}
    ]


@needs_node
def test_the_page_shortcut_ignores_a_held_key() -> None:
    source = APP_JS.read_text(encoding="utf-8")
    script = textwrap.dedent(
        """
        let submits = 0;
        const selectedImages = [];
        function detectPlatform() { return 'mac'; }
        function submitFeedback() { submits += 1; }
        function insertCodeFromClipboard() {}
        function clearAllImages() {}
        function testNotification() {}
        const document = { getElementById() { return null; }, querySelector() { return null; } };
        """
        + _extract_function(source, "_isAriaModalOpen")
        + _extract_function(source, "handleGlobalKeydown")
        + """
        const press = (repeat) => {
          const event = { key: 'Enter', metaKey: true, ctrlKey: false, altKey: false, shiftKey: false,
            repeat, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
          handleGlobalKeydown(event);
          return event.defaultPrevented;
        };
        const first = press(false);
        const held = press(true);
        process.stdout.write(JSON.stringify({ submits, first, held }));
        """
    )
    assert json.loads(_run_shortcuts(script)) == {
        "submits": 1,
        "first": True,
        "held": True,
    }


@needs_node
def test_the_registered_shortcut_ignores_a_held_key() -> None:
    script = _shortcuts_harness(
        """
        let clicks = 0;
        const button = { disabled: false, click() { clicks += 1; } };
        sandbox.document.getElementById = (id) => (id === 'submit-btn' ? button : null);
        const textarea = el('TEXTAREA');
        sandbox.__press({ key: 'Enter', metaKey: true, target: textarea });
        sandbox.__press({ key: 'Enter', metaKey: true, target: textarea, repeat: true });
        process.stdout.write(JSON.stringify({ clicks }));
        """
    )
    assert json.loads(_run_shortcuts(script)) == {"clicks": 1}


@needs_node
def test_enter_mode_ignores_a_held_key_and_still_adds_no_newline() -> None:
    script = _submit_mode_harness(
        """
        const api = sandbox.window.AIIA_FEEDBACK_SUBMIT_MODE;
        api.setMode('enter');
        api.init();
        const { textarea, submitButton } = sandbox.__getElements();
        const first = textarea.dispatch('keydown', { key: 'Enter' });
        const held = textarea.dispatch('keydown', { key: 'Enter', repeat: true });
        process.stdout.write(JSON.stringify({
          clicks: submitButton.clickCalls,
          firstPrevented: first.defaultPrevented,
          heldPrevented: held.defaultPrevented,
        }));
        """
    )
    assert json.loads(_run_mode(script)) == {
        "clicks": 1,
        "firstPrevented": True,
        "heldPrevented": True,
    }


def _panel_keydown_handler() -> str:
    source = PANEL_JS.read_text(encoding="utf-8")
    marker = "textarea.addEventListener('keydown', e => {"
    start = source.index(marker) + len("textarea.addEventListener('keydown', ")
    brace = source.index("{", start)
    depth = 0
    for index in range(brace, len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    raise AssertionError("the keydown handler of the panel textarea was not found")


@needs_node
def test_the_panel_shortcut_ignores_a_held_key() -> None:
    script = (
        "let submits = 0;\n"
        "function isMacLikePlatform() { return true; }\n"
        "function submitFeedback() { submits += 1; }\n"
        "const handler = "
        + _panel_keydown_handler()
        + ";\n"
        + textwrap.dedent(
            """
            const press = (repeat) => {
              const event = { key: 'Enter', metaKey: true, ctrlKey: false, isComposing: false, repeat,
                defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
              handler(event);
              return event.defaultPrevented;
            };
            const first = press(false);
            const held = press(true);
            process.stdout.write(JSON.stringify({ submits, first, held }));
            """
        )
    )
    assert json.loads(_run_shortcuts(script)) == {
        "submits": 1,
        "first": True,
        "held": True,
    }
