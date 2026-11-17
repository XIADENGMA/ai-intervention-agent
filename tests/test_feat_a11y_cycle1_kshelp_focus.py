"""键盘快捷键 cheatsheet overlay 的焦点行为须与 settings 面板一致。

关闭时还原 opener 焦点；Tab 留在 overlay（无可聚焦项时 refocus 卡片）；
显示时对背景 sibling 设 inert。``showOverlay`` 在挂 DOM 前记录
``activeElement``。
"""

from __future__ import annotations

import unittest
from pathlib import Path

JS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard_shortcut_help.js"
)


class TestKshelpFocusManagement(unittest.TestCase):
    """kshelp：焦点还原、Tab 约束、sibling inert。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = JS_PATH.read_text(encoding="utf-8")

    # ------------------------------------------------------------------
    # 1. 模块作用域 _previouslyFocusedElement
    # ------------------------------------------------------------------

    def test_previously_focused_element_variable_exists(self) -> None:
        self.assertIn(
            "var _previouslyFocusedElement = null;",
            self.js,
            "应有模块作用域变量记忆 opener element",
        )

    def test_previously_focused_element_state_present(self) -> None:
        """锁 ``_previouslyFocusedElement`` 与焦点还原行为。"""
        self.assertIn("_previouslyFocusedElement", self.js)

    # ------------------------------------------------------------------
    # 2. showOverlay 在挂 DOM 之前读 activeElement
    # ------------------------------------------------------------------

    def test_show_overlay_captures_active_element_before_dom_append(self) -> None:
        body = _function_body(self.js, "function showOverlay()")
        # activeElement 读取必须出现在 appendChild 之前
        idx_active = body.find("_previouslyFocusedElement = document.activeElement")
        idx_append = body.find("document.body.appendChild(overlay)")
        self.assertGreater(
            idx_active,
            -1,
            "showOverlay 必须读 document.activeElement",
        )
        self.assertGreater(idx_append, -1, "showOverlay 必须挂 overlay")
        self.assertLess(
            idx_active,
            idx_append,
            "activeElement 必须在 appendChild **之前** 读取，"
            "否则 focus 已被 DOM 操作转移",
        )

    # ------------------------------------------------------------------
    # 3 + 4. showOverlay/hideOverlay 调用 _setContainerSiblingsInert
    # ------------------------------------------------------------------

    def test_show_overlay_inerts_container_siblings(self) -> None:
        body = _function_body(self.js, "function showOverlay()")
        self.assertIn(
            "_setContainerSiblingsInert(true)",
            body,
            "showOverlay 必须 inert 背景 .container children",
        )

    def test_hide_overlay_clears_container_siblings_inert(self) -> None:
        body = _function_body(self.js, "function hideOverlay()")
        self.assertIn(
            "_setContainerSiblingsInert(false)",
            body,
            "hideOverlay 必须清掉 .container children 的 inert",
        )

    # ------------------------------------------------------------------
    # 5. hideOverlay restore 焦点 + DOM contains guard
    # ------------------------------------------------------------------

    def test_hide_overlay_restores_previously_focused(self) -> None:
        body = _function_body(self.js, "function hideOverlay()")
        self.assertIn(
            "_previouslyFocusedElement",
            body,
            "hideOverlay 必须引用 _previouslyFocusedElement",
        )
        self.assertIn(
            "prev.focus",
            body,
            "hideOverlay 必须 call prev.focus()",
        )
        # 防 stale element error
        self.assertIn(
            "document.contains(prev)",
            body,
            "hideOverlay 必须用 document.contains 保护，避免对已移除的元素 focus",
        )

    def test_hide_overlay_resets_previously_focused_after_use(self) -> None:
        body = _function_body(self.js, "function hideOverlay()")
        self.assertIn(
            "_previouslyFocusedElement = null",
            body,
            "hideOverlay 必须把 _previouslyFocusedElement 复位到 null，"
            "避免后续 showOverlay 调用读到上一次的 stale 引用",
        )

    # ------------------------------------------------------------------
    # 6. _onTabInOverlay 行为契约
    # ------------------------------------------------------------------

    def test_on_tab_in_overlay_function_exists(self) -> None:
        self.assertIn("function _onTabInOverlay(event)", self.js)

    def test_on_tab_in_overlay_filters_tab_key_only(self) -> None:
        body = _function_body(self.js, "function _onTabInOverlay(event)")
        self.assertIn(
            'event.key !== "Tab"',
            body,
            "_onTabInOverlay 必须只处理 Tab 键，让其他键正常 dispatch",
        )

    def test_on_tab_in_overlay_short_circuits_when_overlay_absent(self) -> None:
        body = _function_body(self.js, "function _onTabInOverlay(event)")
        self.assertIn(
            "if (!overlay) return",
            body,
            "_onTabInOverlay 必须在 overlay 不存在时短路（防 stale listener "
            "在 hide 后仍 fire 的极端 race）",
        )

    def test_on_tab_in_overlay_traps_focus_to_card(self) -> None:
        body = _function_body(self.js, "function _onTabInOverlay(event)")
        self.assertIn(
            "event.preventDefault()",
            body,
            "_onTabInOverlay 必须 preventDefault 阻止 Tab 默认行为",
        )
        self.assertIn(
            "card.focus",
            body,
            "_onTabInOverlay 必须 refocus card（kshelp 0 focusables，双方向都 cycle 回 card）",
        )

    def test_show_overlay_registers_tab_trap_listener(self) -> None:
        body = _function_body(self.js, "function showOverlay()")
        self.assertIn(
            'document.addEventListener("keydown", _onTabInOverlay, true)',
            body,
            "showOverlay 必须挂 _onTabInOverlay 在 capture phase 上",
        )

    def test_hide_overlay_unregisters_tab_trap_listener(self) -> None:
        body = _function_body(self.js, "function hideOverlay()")
        self.assertIn(
            'document.removeEventListener("keydown", _onTabInOverlay, true)',
            body,
            "hideOverlay 必须卸 _onTabInOverlay listener，否则内存泄漏 + "
            "stale handler 风险",
        )

    # ------------------------------------------------------------------
    # 7. test API 暴露
    # ------------------------------------------------------------------

    def test_test_api_exposes_focus_helpers(self) -> None:
        # 抓 window.AIIA_KEYBOARD_SHORTCUT_HELP = { ... } 对象
        idx = self.js.find("window.AIIA_KEYBOARD_SHORTCUT_HELP =")
        self.assertGreater(idx, -1, "test API 入口必须存在")
        # 检查暴露字段
        api_block = self.js[idx : idx + 1500]
        self.assertIn(
            "_onTabInOverlay: _onTabInOverlay",
            api_block,
            "test API 必须暴露 _onTabInOverlay 供 future harness 测试",
        )
        self.assertIn(
            "_setContainerSiblingsInert: _setContainerSiblingsInert",
            api_block,
            "test API 必须暴露 _setContainerSiblingsInert 供测试",
        )

    # ------------------------------------------------------------------
    # 8. _setContainerSiblingsInert + _safelySetInert 实现
    # ------------------------------------------------------------------

    def test_set_container_siblings_inert_iterates_children(self) -> None:
        body = _function_body(self.js, "function _setContainerSiblingsInert(value)")
        self.assertIn(
            'document.querySelector(".container")',
            body,
            "必须 query .container",
        )
        self.assertIn(
            "container.children",
            body,
            "必须遍历 children",
        )
        self.assertIn(
            "_safelySetInert",
            body,
            "必须用 _safelySetInert helper（同 settings-manager.js 模式）",
        )

    def test_safely_set_inert_has_attribute_fallback(self) -> None:
        body = _function_body(self.js, "function _safelySetInert(el, value)")
        self.assertIn("el.inert = value", body, "首选 setter 路径")
        self.assertIn(
            'el.setAttribute("inert", "")',
            body,
            "fallback 走 attribute setter（老浏览器）",
        )


# ----------------------------------------------------------------------
# helper
# ----------------------------------------------------------------------


def _function_body(js: str, signature: str) -> str:
    """从 ``signature`` 起截取 brace-balanced 函数体（避免贪婪 regex）。"""
    start = js.find(signature)
    assert start != -1, f"signature 未找到: {signature}"
    open_idx = js.find("{", start)
    assert open_idx != -1, f"signature 后无 brace: {signature}"
    depth = 0
    for i in range(open_idx, len(js)):
        ch = js[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return js[open_idx : i + 1]
    raise AssertionError(f"未找到匹配的 closing brace: {signature}")


if __name__ == "__main__":
    unittest.main()
