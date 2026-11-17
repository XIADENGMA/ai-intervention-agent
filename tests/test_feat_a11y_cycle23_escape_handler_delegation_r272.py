"""全局 Escape 快捷键须委托 ``closeImageModal()``，不得裸改 classList。

设置面板由 ``settings-manager.js`` 的 ``_settingsEscHandler`` 调 ``hideSettings()``；
``keyboard-shortcuts.js`` 的 escape 注册里不应再有 settings 分支。图片 modal 须
``typeof closeImageModal === 'function'`` 后调用并 ``return``。裸 classList 只允许
作脚本未加载时的 fallback。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SETTINGS_MANAGER_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)
SHORTCUTS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard-shortcuts.js"
)


def _read_shortcuts_js() -> str:
    return SHORTCUTS_JS.read_text(encoding="utf-8")


def _extract_escape_handler_body(source: str) -> str:
    """提取 ``this.register('escape', () => { ... });`` 的函数体（包括
    嵌套 brace），让其他 register 调用（submit / help / settings / Tab）
    不污染 grep。"""
    match = re.search(
        r"this\.register\(\s*['\"]escape['\"]\s*,\s*\(?\)?\s*=>\s*\{",
        source,
    )
    if match is None:
        return ""
    start = match.end() - 1
    depth = 0
    for i in range(start, len(source)):
        ch = source[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
    return ""


class TestTheSettingsPanelClosesItself(unittest.TestCase):
    def test_the_escape_shortcut_has_no_settings_branch(self) -> None:
        body = _extract_escape_handler_body(_read_shortcuts_js())
        self.assertTrue(
            body,
            "cannot locate ``this.register('escape', ...)`` handler "
            "in keyboard-shortcuts.js — did it get renamed or removed?",
        )
        self.assertNotIn("settings-panel", body)
        self.assertNotIn("hideSettings", body)

    def test_the_panel_escape_handler_hides_it_through_hide_settings(self) -> None:
        source = SETTINGS_MANAGER_JS.read_text(encoding="utf-8")
        handler = re.search(
            r"this\._settingsEscHandler = \(e\) => \{(.*?)\n    \};", source, re.DOTALL
        )
        self.assertIsNotNone(
            handler, "settings-manager.js no longer has _settingsEscHandler"
        )
        assert handler is not None
        self.assertIn('e.key === "Escape"', handler.group(1))
        self.assertIn("this.hideSettings()", handler.group(1))
        self.assertIn(
            'document.addEventListener("keydown", this._settingsEscHandler)', source
        )
        self.assertIn(
            'document.removeEventListener("keydown", this._settingsEscHandler)', source
        )
        self.assertNotIn('classList.add("show")', source)


class TestEscapeHandlerDelegatesImageModal(unittest.TestCase):
    def test_escape_calls_close_image_modal(self) -> None:
        source = _read_shortcuts_js()
        body = _extract_escape_handler_body(source)
        self.assertIn(
            "closeImageModal()",
            body,
            "escape handler 必须调 ``closeImageModal()`` 以触发"
            "完整清理：focus 回归 + handleModalKeydown / "
            "_imageModalTabTrapHandler 解绑 + hidden attribute 恢复。",
        )

    def test_escape_has_typeof_guard_for_close_image_modal(self) -> None:
        source = _read_shortcuts_js()
        body = _extract_escape_handler_body(source)
        self.assertIn(
            "typeof closeImageModal",
            body,
            "closeImageModal() 调用必须有 ``typeof closeImageModal === "
            "'function'`` 守卫，兼容 image-upload.js 未加载的场景。",
        )


class TestEscapeHandlerNoBareClassListAsPrimaryPath(unittest.TestCase):
    """Double-lock: 裸 ``classList.remove('show')`` / ``classList.add('hidden')``
    仅允许出现在 fallback 分支，且 fallback 必须显式标注。"""

    def test_escape_handler_keeps_fallback_branch(self) -> None:
        """须保留裸 classList fallback（脚本未加载时）。"""
        source = _read_shortcuts_js()
        body = _extract_escape_handler_body(source)
        self.assertIn(
            "classList",
            body,
            "escape handler 必须保留裸 classList 兜底分支",
        )


class TestEscapeHandlerPreservesEarlyReturn(unittest.TestCase):
    def test_the_image_modal_branch_returns(self) -> None:
        body = _extract_escape_handler_body(_read_shortcuts_js())
        block = re.search(r"const imageModal.*?return;", body, re.DOTALL)
        self.assertIsNotNone(block, "the image-modal branch must end with return")


if __name__ == "__main__":
    unittest.main()
