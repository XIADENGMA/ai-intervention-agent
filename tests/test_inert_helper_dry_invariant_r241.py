"""``_safelySetInert`` 须在 ``app.js`` 与 ``settings-manager.js`` 各有一份，禁止再内联 try/catch 写 ``inert``。

Modal 开关背景 ``inert`` 时，部分引擎对 property 赋值抛错，需 fallback 到
``setAttribute("inert", "")``。两处应用同一 helper 签名与分支，调用点不得再
直接写 ``container.inert =``。

未抽成共享 JS 模块：两文件各几行重复，比新增静态资源与 HTML 引用链更省面。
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


def _extract_function_body(src: str, header_regex: str) -> str:
    match = re.search(rf"{header_regex}\s*\{{(.+?)\n\}}", src, re.DOTALL)
    assert match is not None, f"Cannot find function: {header_regex}"
    return match.group(1)


def _extract_method_body(src: str, header_regex: str) -> str:
    match = re.search(rf"{header_regex}\s*\{{(.+?)\n  \}}", src, re.DOTALL)
    assert match is not None, f"Cannot find method: {header_regex}"
    return match.group(1)


class TestHelperExistsInBothFiles(unittest.TestCase):
    def test_app_js_has_safely_set_inert_function(self) -> None:
        src = _read(APP_JS)
        self.assertRegex(
            src,
            r"function\s+_safelySetInert\s*\([^)]*\)\s*\{",
            msg=(
                "app.js 必须定义 top-level `function _safelySetInert(el, "
                "value)`，由 openCodePasteModal 与 closeCodePasteModal 调用。"
                "若被内联回多处 try/catch，DRY 不变量失效。"
            ),
        )

    def test_settings_js_has_safely_set_inert_method(self) -> None:
        src = _read(SETTINGS_JS)
        self.assertRegex(
            src,
            r"\b_safelySetInert\s*\([^)]*\)\s*\{",
            msg=(
                "settings-manager.js 必须定义 _safelySetInert "
                "method (on SettingsManager class), 由 showSettings + hideSettings "
                "调用 (用 ``this._safelySetInert(...)``)。"
            ),
        )


class TestHelperHasCorrectBehavior(unittest.TestCase):
    def test_app_js_helper_branches_on_value(self) -> None:
        src = _read(APP_JS)
        body = _extract_function_body(src, r"function\s+_safelySetInert\s*\([^)]*\)")
        self.assertIn(
            "el.inert = value",
            body,
            msg=(
                "app.js _safelySetInert 必须用 IDL setter "
                "(``el.inert = value``) 作为主路径，setAttribute 作为 fallback。"
            ),
        )
        self.assertIn(
            'setAttribute("inert"',
            body,
            msg="helper 必须有 setAttribute fallback",
        )
        self.assertIn(
            'removeAttribute("inert"',
            body,
            msg="helper 必须有 removeAttribute fallback",
        )
        self.assertIn(
            "try {",
            body,
            msg="helper 必须 try/catch IDL set",
        )

    def test_settings_js_helper_branches_on_value(self) -> None:
        src = _read(SETTINGS_JS)
        body = _extract_method_body(src, r"_safelySetInert\s*\([^)]*\)")
        for token in (
            "el.inert = value",
            'setAttribute("inert"',
            'removeAttribute("inert"',
            "try {",
        ):
            self.assertIn(
                token,
                body,
                msg=(
                    f"settings-manager.js _safelySetInert 必须包含 "
                    f"{token!r}。否则与 app.js 行为分歧，DRY 假象 (函数名相同但"
                    "实现漂移)。"
                ),
            )


class TestCallSitesUseHelper(unittest.TestCase):
    """modal 开关处须调用 helper，禁止内联 ``.inert`` 赋值。"""

    def test_app_js_callers_use_helper(self) -> None:
        src = _read(APP_JS)
        # 排除掉 helper 定义本身和 ResizeObserver-like 不相关 .inert 出现（理论上没有）。
        helper_def = re.search(r"function\s+_safelySetInert.+?\n\}", src, re.DOTALL)
        assert helper_def is not None
        outside_helper = src.replace(helper_def.group(0), "")
        # 调用点之外不应再出现 container.inert =  inline 赋值。
        inline_set = re.search(r"container\.inert\s*=", outside_helper)
        self.assertIsNone(
            inline_set,
            msg=(
                "app.js 中除 _safelySetInert helper 外，不应再有 "
                "``container.inert = ...`` inline 赋值。请统一通过 helper 调用。"
            ),
        )

    def test_settings_js_callers_use_helper(self) -> None:
        src = _read(SETTINGS_JS)
        helper_def = re.search(
            r"_safelySetInert\s*\([^)]*\)\s*\{.+?\n  \}", src, re.DOTALL
        )
        assert helper_def is not None
        outside_helper = src.replace(helper_def.group(0), "")
        inline_set = re.search(r"container\.inert\s*=", outside_helper)
        self.assertIsNone(
            inline_set,
            msg=(
                "settings-manager.js 中除 _safelySetInert helper "
                "外，不应再有 ``container.inert = ...`` inline 赋值。"
            ),
        )


if __name__ == "__main__":
    unittest.main()
