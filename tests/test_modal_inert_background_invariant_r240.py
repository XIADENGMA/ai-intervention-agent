"""Open modals must set ``inert`` on ``.container`` and clear it on close.

``inert`` blocks focus and pointer events under the dialog better than
``aria-hidden`` or ``pointer-events`` alone. Tests scan ``showSettings`` /
``openCodePasteModal`` and their close paths for ``container.inert`` or
``setAttribute("inert")``.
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
    assert match is not None, f"Cannot find function matching: {header_regex}"
    return match.group(1)


def _extract_method_body(src: str, header_regex: str) -> str:
    match = re.search(rf"{header_regex}\s*\{{(.+?)\n  \}}", src, re.DOTALL)
    assert match is not None, f"Cannot find method matching: {header_regex}"
    return match.group(1)


_OPEN_INERT_PATTERNS = (
    re.compile(r"container\.inert\s*=\s*true"),
    re.compile(r"setAttribute\([\"']inert[\"']"),
    re.compile(r"(?:this\.)?_safelySetInert\([^,]+,\s*true\s*\)"),
    re.compile(r"(?:this\.)?_setContainerSiblingsInert\([^,]+,\s*true\s*\)"),
)

_CLOSE_INERT_PATTERNS = (
    re.compile(r"container\.inert\s*=\s*false"),
    re.compile(r"removeAttribute\([\"']inert[\"']"),
    re.compile(r"(?:this\.)?_safelySetInert\([^,]+,\s*false\s*\)"),
    re.compile(r"(?:this\.)?_setContainerSiblingsInert\([^,]+,\s*false\s*\)"),
)


def _any_match(body: str, patterns: tuple[re.Pattern[str], ...]) -> bool:
    return any(p.search(body) for p in patterns)


class TestSettingsOpenSetsInert(unittest.TestCase):
    def test_show_settings_sets_container_inert_true(self) -> None:
        src = _read(SETTINGS_JS)
        match = re.search(r"showSettings\s*\([^)]*\)\s*\{(.+?)\n  \}", src, re.DOTALL)
        assert match is not None
        body = match.group(1)
        self.assertTrue(
            _any_match(body, _OPEN_INERT_PATTERNS),
            msg=(
                "showSettings 必须把背景标记为 inert (任一形式: "
                "``container.inert = true``, setAttribute('inert', ''), "
                "helper ``this._safelySetInert(container, true)``, 或 "
                "``this._setContainerSiblingsInert(panel, true)``). "
                "没有 inert 时背景仍可被鼠标点击，失去 modal 隔离 (焦点陷阱"
                "只挡键盘，不挡鼠标)。"
            ),
        )


class TestSettingsCloseClearsInert(unittest.TestCase):
    def test_hide_settings_clears_container_inert(self) -> None:
        src = _read(SETTINGS_JS)
        body = _extract_method_body(src, r"hideSettings\(\)")
        self.assertTrue(
            _any_match(body, _CLOSE_INERT_PATTERNS),
            msg=(
                "hideSettings 必须清除 .container 的 inert "
                "(``container.inert = false``, removeAttribute('inert'), 或 "
                "``this._safelySetInert(container, false)``)。残留 inert "
                "会让用户关闭 modal 后主界面无法操作，看起来像 hang 死。"
            ),
        )


class TestCodePasteOpenSetsInert(unittest.TestCase):
    def test_open_code_paste_sets_inert(self) -> None:
        src = _read(APP_JS)
        body = _extract_function_body(src, r"function\s+openCodePasteModal\s*\([^)]*\)")
        self.assertTrue(
            _any_match(body, _OPEN_INERT_PATTERNS),
            msg=(
                "openCodePasteModal 必须把背景 inert (任一形式: "
                "inline container.inert=, _safelySetInert(container, true), "
                "或 _setContainerSiblingsInert(panel, true))。"
            ),
        )


class TestCodePasteCloseClearsInert(unittest.TestCase):
    def test_close_code_paste_clears_inert(self) -> None:
        src = _read(APP_JS)
        body = _extract_function_body(src, r"function\s+closeCodePasteModal\s*\(\)")
        self.assertTrue(
            _any_match(body, _CLOSE_INERT_PATTERNS),
            msg=("closeCodePasteModal 必须清除 .container 的 inert"),
        )


class TestInertUsesDefensivePattern(unittest.TestCase):
    """老浏览器或无 ``inert`` IDL 时须有 try/catch，可落在 ``_safelySetInert`` 内。"""

    def test_settings_js_uses_try_catch_on_inert(self) -> None:
        src = _read(SETTINGS_JS)
        self.assertRegex(
            src,
            r"try\s*\{[^}]*\binert\s*=[^}]*\}\s*catch",
            msg=(
                "settings-manager.js 必须有 try/catch 包裹 .inert "
                "赋值 (老浏览器或 polyfill 覆盖时 fallback 到 setAttribute)。"
                "通常写在 _safelySetInert helper 内，而非每个调用点。"
            ),
        )

    def test_app_js_uses_try_catch_on_inert(self) -> None:
        src = _read(APP_JS)
        self.assertRegex(
            src,
            r"try\s*\{[^}]*\binert\s*=[^}]*\}\s*catch",
            msg=(
                "app.js 必须有 try/catch 包裹 .inert 赋值 "
                "(通常写在 _safelySetInert helper 内)。"
            ),
        )


if __name__ == "__main__":
    unittest.main()
