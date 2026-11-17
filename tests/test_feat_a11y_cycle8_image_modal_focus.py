"""``image-upload.js`` image modal：焦点返回、Tab 陷阱与 click 监听器泄漏。

曾有的问题：每次 ``openImageModal`` 都 ``addEventListener("click", ...)``，监听器累积；
打开后焦点丢失、关闭无法回到触发元素；无 Tab trap，焦点可走到背景。

当前约定（参考 ``keyboard_shortcut_help.js``）：

- ``_imageModalPreviouslyFocusedElement`` 记录触发元素
- ``_imageModalTabTrapHandler`` 把 Tab/Shift+Tab 留在 modal 内
- ``_initImageModalOnce`` 在 DOMContentLoaded 只绑一次背景 click handler

本文件用静态检查锁住上述行为，防止回归。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

JS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "image-upload.js"
)


class TestImageModalEventLeakFix(unittest.TestCase):
    """背景 click handler 不得随每次打开 modal 重复注册。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = JS_PATH.read_text(encoding="utf-8")

    def test_init_function_exists(self) -> None:
        self.assertIn(
            "_initImageModalOnce",
            self.js,
            "需要 _initImageModalOnce() 在 DOMContentLoaded 时只绑一次背景点击 handler",
        )

    def test_init_uses_data_attr_guard(self) -> None:
        self.assertRegex(
            self.js,
            r"modal\.dataset\.aiiaInited\s*=",
            "需要 data-attr 重入保护，防 _initImageModalOnce 被调用多次",
        )

    def test_openimagemodal_does_not_add_click_listener(self) -> None:
        # 找 openImageModal 函数体（从 `function openImageModal` 到下一个
        # `function ` 顶层定义）
        body_match = re.search(
            r"function\s+openImageModal[\s\S]*?(?=\nfunction\s+)", self.js
        )
        self.assertIsNotNone(body_match, "找不到 function openImageModal")
        assert body_match is not None
        body = body_match.group(0)
        # openImageModal 内不得再 addEventListener("click", ...)
        self.assertNotRegex(
            body,
            r'addEventListener\(\s*[\'"]click[\'"]',
            "openImageModal 内部不应再 addEventListener('click', ...)；"
            "应在 _initImageModalOnce 里绑一次",
        )


class TestImageModalFocusReturn(unittest.TestCase):
    """关闭 modal 后焦点回到打开前的触发元素。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = JS_PATH.read_text(encoding="utf-8")

    def test_previously_focused_var_exists(self) -> None:
        self.assertIn(
            "_imageModalPreviouslyFocusedElement",
            self.js,
            "需要 _imageModalPreviouslyFocusedElement 变量记录触发元素",
        )

    def test_open_captures_active_element(self) -> None:
        self.assertRegex(
            self.js,
            r"_imageModalPreviouslyFocusedElement\s*=\s*document\.activeElement",
            "openImageModal 应在 show modal 之前记录 document.activeElement",
        )

    def test_close_restores_focus(self) -> None:
        # 关闭时必须有 document.contains 守护 + try/catch + 复原 focus + 重置 null
        self.assertRegex(
            self.js,
            r"document\.contains\(\s*_imageModalPreviouslyFocusedElement\s*\)",
            "closeImageModal 需要 document.contains 守护（防元素已被移除）",
        )
        self.assertRegex(
            self.js,
            r"_imageModalPreviouslyFocusedElement\s*=\s*null",
            "closeImageModal 应在 restore 后置 null（防 next open 引用旧值）",
        )


class TestImageModalTabTrap(unittest.TestCase):
    """Tab 焦点不得逃出 image modal。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = JS_PATH.read_text(encoding="utf-8")

    def test_tab_trap_handler_exists(self) -> None:
        self.assertIn(
            "_imageModalTabTrapHandler",
            self.js,
            "需要 _imageModalTabTrapHandler，否则 Tab 焦点会逸出 modal",
        )

    def test_tab_trap_filters_tab_key_and_prevent_default(self) -> None:
        m = re.search(
            r"function\s+_imageModalTabTrapHandler[\s\S]*?(?=\nfunction\s+|\n\}\s*\n)",
            self.js,
        )
        self.assertIsNotNone(m, "找不到 _imageModalTabTrapHandler 函数体")
        assert m is not None
        body = m.group(0)
        self.assertRegex(
            body,
            r'event\.key\s*!==\s*[\'"]Tab[\'"]',
            "_imageModalTabTrapHandler 应短路非 Tab 事件",
        )
        self.assertIn(
            "event.preventDefault()",
            body,
            "Tab handler 应 preventDefault 防焦点逸出",
        )

    def test_open_close_register_unregister_tab_handler(self) -> None:
        # open 注册 keydown trap，close 必须 remove，否则会泄漏
        self.assertIn(
            'addEventListener("keydown", _imageModalTabTrapHandler)',
            self.js,
            "openImageModal 需要 addEventListener Tab trap",
        )
        self.assertIn(
            'removeEventListener("keydown", _imageModalTabTrapHandler)',
            self.js,
            "closeImageModal 需要 removeEventListener Tab trap（否则会 leak）",
        )


if __name__ == "__main__":
    unittest.main()
