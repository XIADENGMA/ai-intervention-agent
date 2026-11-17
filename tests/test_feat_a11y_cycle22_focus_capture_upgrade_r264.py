"""设置面板与代码粘贴弹窗关闭时恢复 ``document.activeElement`` 快照，含 fallback。

同 image-modal：打开时记下焦点，关闭时用 ``document.contains`` 再 focus；保留 ``#settings-btn`` / ``#feedback-text`` 兜底路径。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

SETTINGS_JS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)

APP_JS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "app.js"
)


class TestSettingsPanelFocusCapture(unittest.TestCase):
    """settings-panel showSettings/hideSettings capture-activeElement 升级。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = SETTINGS_JS_PATH.read_text(encoding="utf-8")

    def test_show_settings_captures_active_element(self) -> None:
        """``showSettings()`` 必须在打开 panel 前快照 ``document.activeElement``."""
        body_match = re.search(
            r"async\s+showSettings\s*\(\s*\)\s*\{[\s\S]*?(?=\n  _setContainerSiblingsInert\b)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 async showSettings() 函数体")
        assert body_match is not None
        body = body_match.group(0)
        self.assertRegex(
            body,
            r"this\._previouslyFocusedElement\s*=\s*document\.activeElement",
            "settings-panel 缺 capture：showSettings 必须 "
            "this._previouslyFocusedElement = document.activeElement",
        )

    def test_hide_settings_checks_document_contains(self) -> None:
        """``hideSettings()`` 关闭后必须 ``document.contains(prev)`` 兜底，
        防止快照元素已脱离 DOM（如 SSE 重渲染）时盲调 ``prev.focus()``."""
        body_match = re.search(
            r"hideSettings\s*\(\s*\)\s*\{[\s\S]*?(?=\n  async testNotification\b)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 hideSettings() 函数体")
        assert body_match is not None
        body = body_match.group(0)
        self.assertRegex(
            body,
            r"document\.contains\(\s*prev\s*\)",
            "settings-panel hideSettings 缺 document.contains(prev) 兜底",
        )

    def test_hide_settings_preserves_fallback_to_settings_btn(self) -> None:
        """``hideSettings()`` 必须保留 ``#settings-btn`` 作 fallback；
        原触发元素失踪/inert 时不能丢恢复语义。"""
        body_match = re.search(
            r"hideSettings\s*\(\s*\)\s*\{[\s\S]*?(?=\n  async testNotification\b)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 hideSettings() 函数体")
        assert body_match is not None
        body = body_match.group(0)
        self.assertIn(
            'document.getElementById("settings-btn")',
            body,
            "settings-panel hideSettings 应保留 #settings-btn fallback —— 升级前语义",
        )

    def test_hide_settings_clears_captured_ref_to_avoid_stale(self) -> None:
        """``hideSettings()`` 必须在恢复后 ``_previouslyFocusedElement = null``，
        防止下次 showSettings 之前 stale 引用持有 detached DOM（leak）。"""
        body_match = re.search(
            r"hideSettings\s*\(\s*\)\s*\{[\s\S]*?(?=\n  async testNotification\b)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 hideSettings() 函数体")
        assert body_match is not None
        body = body_match.group(0)
        self.assertRegex(
            body,
            r"this\._previouslyFocusedElement\s*=\s*null",
            "settings-panel hideSettings 必须 clear _previouslyFocusedElement "
            "—— 防 stale DOM 引用 leak",
        )


class TestCodePasteModalFocusCapture(unittest.TestCase):
    """code-paste-modal open/close capture-activeElement 升级。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = APP_JS_PATH.read_text(encoding="utf-8")

    def test_module_declares_previously_focused_state_var(self) -> None:
        """模块顶层必须有 ``_codePasteModalPreviouslyFocusedElement`` 全局
        state，pattern 对齐 ``_imageModalPreviouslyFocusedElement``。"""
        self.assertRegex(
            self.js,
            r"let\s+_codePasteModalPreviouslyFocusedElement\s*=\s*null",
            "code-paste-modal 缺顶层 state var _codePasteModalPreviouslyFocusedElement",
        )

    def test_open_code_paste_modal_captures_active_element(self) -> None:
        """``openCodePasteModal()`` 必须 snapshot ``document.activeElement``."""
        body_match = re.search(
            r"function\s+openCodePasteModal\s*\([^)]*\)\s*\{[\s\S]*?(?=\nfunction\s+closeCodePasteModal\b)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 function openCodePasteModal")
        assert body_match is not None
        body = body_match.group(0)
        self.assertRegex(
            body,
            r"_codePasteModalPreviouslyFocusedElement\s*=\s*document\.activeElement",
            "openCodePasteModal 缺 capture：必须 "
            "_codePasteModalPreviouslyFocusedElement = document.activeElement",
        )

    def test_close_code_paste_modal_checks_document_contains(self) -> None:
        """``closeCodePasteModal()`` 必须 ``document.contains(prev)`` 兜底."""
        body_match = re.search(
            r"function\s+closeCodePasteModal\s*\(\s*\)\s*\{[\s\S]*?(?=\n/\*\*|\nfunction\s+)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 function closeCodePasteModal")
        assert body_match is not None
        body = body_match.group(0)
        self.assertRegex(
            body,
            r"document\.contains\(\s*prev\s*\)",
            "closeCodePasteModal 缺 document.contains(prev) 兜底",
        )

    def test_close_code_paste_modal_preserves_fallback_to_feedback_text(
        self,
    ) -> None:
        """``closeCodePasteModal()`` 必须保留 ``#feedback-text`` fallback，
        不能丢升级前的恢复语义。"""
        body_match = re.search(
            r"function\s+closeCodePasteModal\s*\(\s*\)\s*\{[\s\S]*?(?=\n/\*\*|\nfunction\s+)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 function closeCodePasteModal")
        assert body_match is not None
        body = body_match.group(0)
        self.assertIn(
            'document.getElementById("feedback-text")',
            body,
            "closeCodePasteModal 应保留 #feedback-text fallback —— 升级前语义",
        )


if __name__ == "__main__":
    unittest.main()
