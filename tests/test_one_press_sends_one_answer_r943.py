"""一次按键只应提交一次；按住不放不得发出下一任务的草稿。

``app.js`` 的 Cmd/Ctrl+Enter 直接调 ``submitFeedback()``，不随提交按钮禁用状态变化。
快速连按会在同一任务上提交两次（200 后 409）。

按住时 ``event.repeat`` 会在提交完成、焦点切到下一任务输入框后继续触发，
把下一任务的草稿也提交。网页快捷键、Enter 提交模式、VS Code 面板均须拦住重复。

``submitFeedback`` 在提交途中（按钮禁用）直接返回；各处提交键忽略 ``event.repeat``。

The Rust cutover removed the Python code that this file tested. Only the test of the VS Code panel shortcut stays. The other tests ran the removed page script. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import shutil
import textwrap
from pathlib import Path

import pytest

from tests.test_keyboard_shortcuts_tab_native_r733 import _run_node as _run_shortcuts

REPO_ROOT = Path(__file__).resolve().parent.parent
PANEL_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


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
