"""R944 回归护栏：贴了图片时，在输入框里按 Delete 删的是字，不是全部图片。

背景：

- ``app.js`` 的 ``handleGlobalKeydown`` 挂在整个文档上，``Delete`` 键在贴了图片时
  ``preventDefault()`` 并 ``clearAllImages()``，不看焦点在哪里。Delete 是向后删除一个字的键
  （Windows、Linux 的 Delete，macOS 的 fn+Delete）：在反馈输入框里按下去，字没删掉，贴的图片
  全没了；设置面板的输入框里也一样。真实浏览器里：输入框写着 ``abc``、光标在 a 后面、贴了一张图，
  按 Delete 之后文字还是 ``abc``，图片从 1 张变成 0 张。这个键没有写进快捷键帮助，帮助里说的是
  在输入框之外按快捷键。

现在焦点在输入框、文本框、下拉框或可编辑内容里时，Delete 交给那个控件；焦点在别处时照旧清空图片。
"""

from __future__ import annotations

import json
import shutil
import textwrap
from pathlib import Path

import pytest

from tests.test_keyboard_shortcuts_tab_native_r733 import _run_node
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

APP_JS = (
    Path(__file__).resolve().parents[1] / "src/ai_intervention_agent/static/js/app.js"
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def _press(targets_js: str) -> list:
    source = APP_JS.read_text(encoding="utf-8")
    script = (
        textwrap.dedent(
            """
            console.debug = () => {};  // stdout carries the result only
            let cleared = 0;
            let selectedImages = [{ name: 'shot.png' }];
            function detectPlatform() { return 'mac'; }
            function submitFeedback() {}
            function insertCodeFromClipboard() {}
            function clearAllImages() { cleared += 1; selectedImages = []; }
            function testNotification() {}
            function _isAriaModalOpen() { return false; }  // R1063: no dialog is over the page here
            const document = { getElementById() { return null; } };
            """
        )
        + (
            _extract_function(source, "isEditableTarget") + "\n"
            if "function isEditableTarget(" in source
            else ""
        )
        + _extract_function(source, "handleGlobalKeydown")
        + textwrap.dedent(
            """
            const results = [];
            for (const target of TARGETS) {
              cleared = 0;
              selectedImages = [{ name: 'shot.png' }];
              const event = { key: 'Delete', metaKey: false, ctrlKey: false, altKey: false,
                shiftKey: false, repeat: false, target, defaultPrevented: false,
                preventDefault() { this.defaultPrevented = true; } };
              handleGlobalKeydown(event);
              results.push([cleared, event.defaultPrevented]);
            }
            process.stdout.write(JSON.stringify(results));
            """
        ).replace("TARGETS", targets_js)
    )
    return json.loads(_run_node(script))


@needs_node
def test_delete_in_a_field_is_left_to_the_field() -> None:
    results = _press(
        "[{ tagName: 'TEXTAREA' }, { tagName: 'input' }, { tagName: 'SELECT' },"
        " { tagName: 'DIV', isContentEditable: true }]"
    )
    assert results == [[0, False]] * 4


@needs_node
def test_control_delete_outside_any_field_still_clears_the_images() -> None:
    results = _press("[{ tagName: 'BODY' }, { tagName: 'BUTTON' }, null]")
    assert results == [[1, True]] * 3
