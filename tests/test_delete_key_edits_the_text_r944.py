"""贴了图时，输入框里按 Delete 应删字，而不是清空全部图片。

``handleGlobalKeydown`` 曾全局拦截 Delete：有图时 ``clearAllImages()``，不区分焦点。
焦点在输入框、文本框、下拉框或可编辑区域时，Delete 交给该控件；焦点在别处时仍清空图片。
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
            function _isAriaModalOpen() { return false; }  // no dialog is over the page here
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
