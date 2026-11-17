"""Open modals must stay interactive when the page background is inert.

Modals sit inside ``.container``; setting ``container.inert`` blocked the dialog too.
``_setContainerSiblingsInert`` inerts siblings only. Nested paths are covered in
``test_modal_inert_nested_dialog_r732.py``. These tests grep for the helper, not
``container.inert =``.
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


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _extract_function_body(src: str, header_pattern: str) -> str:
    """Scan from header forward, counting braces until depth returns to 0.

    ``header_pattern`` may NOT include the opening brace. This helper
    appends a search for ``\\([^)]*\\)\\s*\\{`` to skip over the
    parameter list, then brace-counts to find the matching close.
    Avoids the regex pitfall of stopping at the first ``}`` inside
    the function body (e.g. ``if (...) { ... }`` blocks).
    """
    header_match = re.search(header_pattern + r"\s*\([^)]*\)\s*\{", src)
    if not header_match:
        return ""
    start = header_match.end()
    depth = 1
    i = start
    while i < len(src) and depth > 0:
        ch = src[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
        i += 1
    return src[start : i - 1]


class TestHelperExists(unittest.TestCase):
    def test_app_js_has_set_container_siblings_inert(self) -> None:
        src = _read(APP_JS)
        self.assertRegex(
            src,
            r"function\s+_setContainerSiblingsInert\s*\(",
            "app.js 必须有 _setContainerSiblingsInert(modalEl, value) helper, "
            "替代 container.inert= 直接写。modal 在 .container 内时,"
            " container.inert=true 会让 modal 自己也变成 inert, "
            "完全无法交互。",
        )

    def test_settings_js_has_set_container_siblings_inert(self) -> None:
        src = _read(SETTINGS_JS)
        self.assertRegex(
            src,
            r"_setContainerSiblingsInert\s*\(",
            "settings-manager.js 必须有 _setContainerSiblingsInert method "
            "(同 app.js, 但作为 SettingsManager class method)。两个文件必须用"
            "一致的 helper 名称，不能一边修一边漏。",
        )


class TestHelperIteratesChildrenExcludingModal(unittest.TestCase):
    def test_app_js_helper_iterates_children_and_skips_open_modal(self) -> None:
        src = _read(APP_JS)
        body = _extract_function_body(src, r"function\s+_setContainerSiblingsInert")
        self.assertIn(
            "container.children",
            body,
            "_setContainerSiblingsInert 必须遍历 container.children, "
            "不能只调一次 container.inert=。",
        )
        self.assertRegex(
            body,
            r"if\s*\(\s*child\s*===?\s*openModalEl\s*\)\s*continue",
            "helper 必须明确 skip openModalEl。不 skip 就会把 modal "
            "自己也 inert 掉。assertRegex 找的是 "
            "`if (child === openModalEl) continue` 这类 idiomatic 写法。",
        )
        self.assertIn(
            "parentElement",
            body,
            "helper 必须从 dialog 一路向上走到 .container, 在每一层 inert "
            "兄弟节点；dialog 不是 .container 的直接子节点时 (如 #code-paste-panel) "
            "只处理 container.children 会把它的祖先 inert 掉，dialog 随之失效。",
        )
        self.assertRegex(
            body,
            r"if\s*\(\s*sibling\s*===?\s*pathNode\s*\)\s*continue",
            "helper 在每一层都必须跳过通向 dialog 的那个节点。",
        )

    def test_settings_js_helper_iterates_children_and_skips_open_modal(self) -> None:
        src = _read(SETTINGS_JS)
        body = _extract_function_body(src, r"\n\s*_setContainerSiblingsInert")
        self.assertIn(
            "container.children",
            body,
            "settings-manager helper 同 app.js 必须遍历 container.children。",
        )
        self.assertRegex(
            body,
            r"if\s*\(\s*child\s*===?\s*openModalEl\s*\)\s*continue",
            "settings-manager helper 必须 skip openModalEl。",
        )
        self.assertIn(
            "parentElement",
            body,
            "settings-manager helper 同 app.js 必须沿祖先链向上处理兄弟节点。",
        )
        self.assertRegex(
            body,
            r"if\s*\(\s*sibling\s*===?\s*pathNode\s*\)\s*continue",
            "settings-manager helper 在每一层都必须跳过通向 dialog 的节点。",
        )


class TestOpenClosePathsUseNewHelper(unittest.TestCase):
    def test_open_code_paste_uses_new_helper(self) -> None:
        src = _read(APP_JS)
        body = _extract_function_body(src, r"function\s+openCodePasteModal")
        self.assertIn(
            "_setContainerSiblingsInert(panel, true)",
            body,
            "openCodePasteModal 必须用 _setContainerSiblingsInert 而非 "
            "_safelySetInert(container)。找不到 `_setContainerSiblingsInert(panel, true)` 调用。",
        )

    def test_close_code_paste_uses_new_helper(self) -> None:
        src = _read(APP_JS)
        body = _extract_function_body(src, r"function\s+closeCodePasteModal")
        self.assertIn(
            "_setContainerSiblingsInert(panel, false)",
            body,
            "closeCodePasteModal 必须用新 helper 把 inert 清掉。"
            "open 用了新 helper 但 close 没用，会让 inert 永远不被清。",
        )

    def test_show_settings_uses_new_helper(self) -> None:
        src = _read(SETTINGS_JS)
        self.assertRegex(
            src,
            r"showSettings[\s\S]{0,2000}?_setContainerSiblingsInert\s*\(\s*panel\s*,\s*true\s*\)",
            "showSettings 必须用新 helper 而非旧 container.inert=。",
        )

    def test_hide_settings_uses_new_helper(self) -> None:
        src = _read(SETTINGS_JS)
        self.assertRegex(
            src,
            r"hideSettings[\s\S]{0,2000}?_setContainerSiblingsInert\s*\(\s*panel\s*,\s*false\s*\)",
            "hideSettings 必须用新 helper 清 inert。",
        )


class TestNoRegressionToContainerDirectInert(unittest.TestCase):
    """Pattern B regression guard: don't let anyone re-introduce
    `container.inert = …` or call the old direct helper from a
    modal open/close path."""

    def test_app_js_no_container_inert_in_modal_paths(self) -> None:
        src = _read(APP_JS)
        for func in ("openCodePasteModal", "closeCodePasteModal"):
            body = _extract_function_body(src, rf"function\s+{func}")
            self.assertNotIn(
                "container.inert =",
                body,
                f"regression guard: {func} 不能再含 `container.inert = …`. "
                "请改用 _setContainerSiblingsInert(panel, true/false) helper。",
            )
            self.assertNotIn(
                '_safelySetInert(document.querySelector(".container")',
                body,
                f"regression guard: {func} 不能再调 "
                "_safelySetInert(document.querySelector('.container'), …)。"
                "请改用 _setContainerSiblingsInert。",
            )

    def test_settings_js_no_container_inert_in_modal_paths(self) -> None:
        src = _read(SETTINGS_JS)
        for func in (r"showSettings", r"hideSettings"):
            match = re.search(rf"{func}\s*\([^)]*\)\s*\{{(.+?)\n\s*\}}", src, re.DOTALL)
            if not match:
                continue
            body = match.group(1)
            self.assertNotRegex(
                body,
                r"this\._safelySetInert\s*\(\s*container\s*,",
                f"regression guard: {func} 不能再直接 "
                "this._safelySetInert(container, …) — 会让 modal "
                "(.container 的 child) 也变 inert。改用 "
                "this._setContainerSiblingsInert(panel, true/false)。",
            )


if __name__ == "__main__":
    unittest.main()
