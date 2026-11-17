"""``loadConfig()`` null-guards DOM nodes after ``await``.

After ``/api/config``, missing ``#description``, ``#options-container``, or ``#separator`` used to
throw and surface as load failure. All three paths must check before use. Other guarded flows
(submitFeedback, openConfigFileInIde) must stay in place. ``copyCodeToClipboard`` was removed.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"


def _strip_js_comments(src: str) -> str:
    """剥离 ``//`` 与 ``/* */`` 注释。"""
    out: list[str] = []
    i = 0
    n = len(src)
    in_string: str | None = None
    while i < n:
        ch = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if in_string:
            if ch == "\\" and i + 1 < n:
                out.append(ch + nxt)
                i += 2
                continue
            if ch == in_string:
                in_string = None
            out.append(ch)
            i += 1
            continue
        if ch in ('"', "'", "`"):
            in_string = ch
            out.append(ch)
            i += 1
            continue
        if ch == "/" and nxt == "/":
            j = src.find("\n", i)
            if j == -1:
                break
            i = j
            continue
        if ch == "/" and nxt == "*":
            j = src.find("*/", i + 2)
            if j == -1:
                break
            i = j + 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _extract_function_body(src: str, fn_signature_regex: str) -> str:
    """从源码中提取首次匹配的函数 body。"""
    match = re.search(fn_signature_regex, src)
    assert match is not None, f"找不到函数签名 ``{fn_signature_regex}``"
    start = match.end()
    open_brace = src.find("{", start)
    assert open_brace >= 0
    depth = 1
    i = open_brace + 1
    in_string = None
    while i < len(src) and depth > 0:
        ch = src[i]
        if in_string:
            if ch == "\\" and i + 1 < len(src):
                i += 2
                continue
            if ch == in_string:
                in_string = None
        else:
            if ch in ('"', "'", "`"):
                in_string = ch
            elif ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    return src[open_brace : i + 1]
        i += 1
    raise AssertionError("brace mismatch")


class TestLoadConfigNullChecksR285(unittest.TestCase):
    """``loadConfig()`` 三处 DOM 访问都有 null check。"""

    src = APP_JS.read_text(encoding="utf-8")

    def setUp(self) -> None:
        self.body = _extract_function_body(
            self.src, r"async\s+function\s+loadConfig\s*\(\s*\)\s*"
        )

    def test_description_null_check(self) -> None:
        """``#description`` 必须 null check 后才 renderMarkdownContent。"""
        code = _strip_js_comments(self.body)
        self.assertRegex(
            code,
            r"const\s+descriptionElement\s*=\s*document\.getElementById\(\s*[\'\"]description[\'\"]\s*\)",
            "``descriptionElement`` 必须先拿到局部变量",
        )
        self.assertRegex(
            code,
            r"if\s*\(\s*descriptionElement\s*\)\s*\{[\s\S]{0,200}?renderMarkdownContent",
            "``renderMarkdownContent`` 必须包在 ``if (descriptionElement) {...}`` 块内",
        )

    def test_options_container_null_check(self) -> None:
        """``#options-container`` + ``#separator`` 必须 null check。"""
        code = _strip_js_comments(self.body)
        self.assertRegex(
            code,
            r"if\s*\(\s*!\s*optionsContainer\s*\|\|\s*!\s*separator\s*\)",
            "options-container / separator 任一缺失必须 short-circuit "
            "(``if (!optionsContainer || !separator)``) 跳过 options 渲染",
        )


class TestR268R279R280PreservedR285(unittest.TestCase):
    """submitFeedback / openConfigFileInIde 的既有 null guard 仍在。"""

    app_src = APP_JS.read_text(encoding="utf-8")

    def test_r268_finally_null_check_preserved(self) -> None:
        self.assertRegex(
            self.app_src,
            r"finally\s*\{[\s\S]{0,800}?if\s*\(\s*submitBtn\s*\)",
            "sanity: submitBtn finally 块内仍有 null-check",
        )

    def test_r280_submit_entry_preserved(self) -> None:
        self.assertRegex(
            self.app_src,
            r"feedbackTextEl\s*=\s*document\.getElementById\(\s*[\'\"]feedback-text[\'\"]\s*\)",
            "sanity: feedback-text 入口仍有 null-check",
        )

    def test_r279_settings_manager_preserved(self) -> None:
        sm = (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "static"
            / "js"
            / "settings-manager.js"
        ).read_text(encoding="utf-8")
        self.assertRegex(
            sm,
            r"finally\s*\{[\s\S]{0,800}?getElementById\(",
            "sanity: settings-manager finally 块内仍有 null-check",
        )


if __name__ == "__main__":
    unittest.main()
