"""Modal dialogs trap Tab focus and restore focus on close.

For ``#code-paste-panel`` and ``#settings-panel``:

1. Keydown handlers delegate non-Escape keys to ``DOMSecurity.trapTabFocus``
   (shared in ``dom-security.js``).
2. The trap cycles focus within visible focusable elements.
3. Close handlers return focus to ``#feedback-text`` or ``#settings-btn``.

Source-text checks only (no browser harness).
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"
SETTINGS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)
DOM_SECURITY_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "dom-security.js"
)


def _trap_tab_focus_body() -> str:
    match = re.search(
        r"static\s+trapTabFocus\s*\([^)]*\)\s*\{(.+?)\n  \}",
        _read(DOM_SECURITY_JS),
        re.DOTALL,
    )
    assert match is not None, "DOMSecurity.trapTabFocus missing in dom-security.js"
    return match.group(1)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


class TestCodePasteModalHasFocusTrap(unittest.TestCase):
    def test_keydown_handler_handles_tab_not_just_escape(self) -> None:
        src = _read(APP_JS)
        match = re.search(
            r"function\s+handleCodePasteModalKeydown\s*\([^)]*\)\s*\{(.+?)\n\}",
            src,
            re.DOTALL,
        )
        assert match is not None, "Cannot find handleCodePasteModalKeydown"
        body = match.group(1)
        self.assertIn(
            "window.DOMSecurity.trapTabFocus(panel, event)",
            body,
            msg=(
                "handleCodePasteModalKeydown 必须调用 "
                "DOMSecurity.trapTabFocus（Tab 焦点陷阱，与全站共用一份 helper）。"
                "若只处理 Escape，Tab 会落到背景元素，失去模态隔离。"
            ),
        )

    def test_focus_trap_helper_uses_standard_focusable_selector(self) -> None:
        body = _trap_tab_focus_body()
        for selector in ("button", "input", "textarea", "tabindex"):
            self.assertIn(
                selector,
                body,
                msg=(
                    f"DOMSecurity.trapTabFocus 焦点选择器必须覆盖 "
                    f"{selector!r} (W3C ARIA Authoring Practices 1.2 标准)。"
                    "缺失会让某类可聚焦元素被遗漏，导致 Tab 跳过或卡住。"
                ),
            )
        self.assertIn("event.preventDefault()", body)
        self.assertIn("shiftKey", body)

    def test_close_modal_restores_focus(self) -> None:
        src = _read(APP_JS)
        match = re.search(
            r"function\s+closeCodePasteModal\s*\(\)\s*\{(.+?)\n\}",
            src,
            re.DOTALL,
        )
        assert match is not None
        body = match.group(1)
        self.assertIn(
            'document.getElementById("feedback-text")',
            body,
            msg=(
                "closeCodePasteModal 必须把焦点还给 "
                "#feedback-text (modal 触发点的主战场)。不还焦点会让"
                "用户的键盘 cursor 落在 body 上，必须重新 Tab 才能继续。"
            ),
        )
        self.assertIn(
            "focusCodePasteModalRestoreTarget(feedbackTextarea)",
            body,
            msg=(
                "#feedback-text fallback 必须通过 "
                "scroll-safe focus helper 恢复焦点，而不是裸 focus()。"
            ),
        )
        self.assertRegex(
            src,
            r"function\s+focusCodePasteModalRestoreTarget[\s\S]*?"
            r"focus\(\{\s*preventScroll:\s*true\s*\}\)",
            msg=(
                "code-paste modal restore helper 必须优先 "
                "focus({ preventScroll: true })，避免关闭 modal 时页面跳动。"
            ),
        )


class TestSettingsPanelHasFocusTrap(unittest.TestCase):
    def test_settings_esc_handler_handles_tab(self) -> None:
        src = _read(SETTINGS_JS)
        self.assertRegex(
            src,
            r"window\.DOMSecurity\.trapTabFocus\(panel,\s*e\)",
            msg=(
                "settings-manager.js _settingsEscHandler 必须把"
                "Escape 以外的按键交给 DOMSecurity.trapTabFocus（Tab 焦点陷阱，"
                "与 code-paste 对话框共用 helper）。当前 pattern："
                "window.DOMSecurity.trapTabFocus(panel, e)。"
            ),
        )

    def test_hide_settings_restores_focus_to_settings_btn(self) -> None:
        src = _read(SETTINGS_JS)
        match = re.search(r"hideSettings\s*\(\)\s*\{(.+?)\n  \}", src, re.DOTALL)
        assert match is not None
        body = match.group(1)
        self.assertRegex(
            body,
            r'getElementById\("settings-btn"\)',
            msg=("hideSettings() 必须把焦点还给 #settings-btn (modal 的打开按钮)。"),
        )
        self.assertIn(
            "this._focusElementWithoutScroll(settingsBtn)",
            body,
            msg=(
                "hideSettings() 必须通过 scroll-safe "
                "focus helper 恢复 settingsBtn 焦点。"
            ),
        )
        self.assertRegex(
            src,
            r"_focusElementWithoutScroll\s*\([^)]*\)\s*\{[\s\S]*?"
            r"focus\(\{\s*preventScroll:\s*true\s*\}\)",
            msg=(
                "settings restore helper 必须优先 "
                "focus({ preventScroll: true })，避免关闭设置面板时页面跳动。"
            ),
        )


class TestFocusTrapDoesNotMatchHiddenElements(unittest.TestCase):
    """trap 必须用 offsetParent !== null 之类的可见性判定，避免把 hidden 元素当焦点。"""

    def test_shared_trap_filters_visible(self) -> None:
        self.assertIn(
            "offsetParent",
            _trap_tab_focus_body(),
            msg=(
                "DOMSecurity.trapTabFocus 必须用 offsetParent !== "
                "null 过滤掉 display:none / 父级 hidden 的元素，否则 Tab 会跳到"
                "不可见的元素上，用户看不到焦点指示。"
            ),
        )


if __name__ == "__main__":
    unittest.main()
