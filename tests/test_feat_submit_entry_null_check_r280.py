"""``app.js::submitFeedback()`` 入口须 null-guard DOM 引用。

Ctrl/Cmd+Enter、任务切换或 SSE 重渲染时 ``feedback-text`` /
``submit-btn`` 可能尚未挂载；链式 ``.value`` 会 TypeError，被 catch
后显示误导性网络错误。

契约：``feedback-text`` 缺失则静默 return；``submit-btn`` 缺失仍提交，
仅跳过 loading UI。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"


def _strip_js_comments(src: str) -> str:
    """粗略剥离 ``//`` 与 ``/* ... */`` 注释，保留代码与字符串字面值。
    用于 invariant 检查时让 regex 不误匹配文档/注释里的 bad-pattern 示例。"""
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
            # 行注释
            j = src.find("\n", i)
            if j == -1:
                break
            i = j
            continue
        if ch == "/" and nxt == "*":
            # 块注释
            j = src.find("*/", i + 2)
            if j == -1:
                break
            i = j + 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _extract_function_body(src: str, fn_signature_regex: str) -> str:
    """从源码中提取首次匹配 fn signature 的函数 body（粗略大括号匹配）。"""
    match = re.search(fn_signature_regex, src)
    assert match is not None, f"找不到函数签名 ``{fn_signature_regex}``"
    start = match.end()
    open_brace = src.find("{", start)
    assert open_brace >= 0, "函数签名后找不到 ``{``"
    depth = 1
    i = open_brace + 1
    in_string = None
    while i < len(src) and depth > 0:
        ch = src[i]
        if in_string:
            if ch == "\\":
                i += 2
                continue
            if ch == in_string:
                in_string = None
        else:
            if ch in ("'", '"', "`"):
                in_string = ch
            elif ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    return src[open_brace : i + 1]
        i += 1
    raise AssertionError("function body brace mismatch")


class TestSubmitFeedbackEntryNullCheckR280(unittest.TestCase):
    """``submitFeedback()`` 入口 DOM null-guard。"""

    src = APP_JS.read_text(encoding="utf-8")

    def setUp(self) -> None:
        self.body = _extract_function_body(
            self.src, r"async\s+function\s+submitFeedback\s*\(\s*\)\s*"
        )

    def test_feedback_text_null_guard(self) -> None:
        """``feedback-text`` 必须先 null check 再 ``.value.trim()``。"""
        code_only = _strip_js_comments(self.body)
        self.assertNotRegex(
            code_only,
            r'getElementById\(\s*[\'"]feedback-text[\'"]\s*\)\.value',
            "``submitFeedback()`` 不能直接 "
            '``getElementById("feedback-text").value`` (键盘快捷键 + 任务切换'
            "并发场景下 ``feedback-text`` 可能 null → TypeError 被 catch 翻成"
            '误导性 ``"网络错误"`` toast)',
        )
        # 必须先把 element 拿出来，null check，再访问 .value
        self.assertRegex(
            self.body,
            r"feedbackTextEl\s*=\s*document\.getElementById",
            "必须先把 ``feedback-text`` 拿到 ``feedbackTextEl`` 局部变量",
        )
        self.assertRegex(
            self.body,
            r"if\s*\(\s*!\s*feedbackTextEl\s*\)",
            "必须 ``if (!feedbackTextEl) return;`` early-return (避免后续"
            "继续访问 .value 抛 TypeError)",
        )

    def test_feedback_text_early_returns_silently(self) -> None:
        """``feedback-text`` null → early return（不污染网络错误 toast）。"""
        self.assertRegex(
            self.body,
            r"if\s*\(\s*!\s*feedbackTextEl\s*\)\s*\{[\s\S]*?return\s*;",
            "``feedback-text`` null 必须 early return (silently abort, "
            "不要 fall-through 到 catch 路径)",
        )

    def test_submit_btn_null_guard_in_try_block(self) -> None:
        """``submit-btn`` 必须 null check，不能 early return。"""
        # 在 try 块内必须有 submit-btn null check
        self.assertRegex(
            self.body,
            r'submitBtn\s*=\s*document\.getElementById\(\s*"submit-btn"\s*\)',
            "try 块入口必须把 submit-btn 拿到局部变量 ``submitBtn``",
        )
        self.assertRegex(
            self.body,
            r"if\s*\(\s*submitBtn\s*\)\s*\{",
            "``submitBtn`` 必须 null check (``if (submitBtn) { ... }``)。"
            "DOM 缺失时 UI loading state 跳过即可，**不能** 因此 abort fetch"
            "(反馈不能因 UI 缺失就丢失)",
        )


class TestR268R279PreservedR280(unittest.TestCase):
    """submitFeedback finally 与 settings-manager 的 null 兜底仍在。"""

    app_src = APP_JS.read_text(encoding="utf-8")

    def test_app_js_r268_finally_still_null_checked(self) -> None:
        """app.js finally 仍含 ``if (submitBtn)``。"""
        self.assertRegex(
            self.app_src,
            r"finally\s*\{[\s\S]{0,800}?if\s*\(\s*submitBtn\s*\)",
            "sanity: app.js submitFeedback finally 块必须仍有 ``if (submitBtn)`` 兜底",
        )

    def test_settings_manager_r279_still_present(self) -> None:
        """settings-manager.js finally null-check 仍在。"""
        sm_path = (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "static"
            / "js"
            / "settings-manager.js"
        )
        sm_src = sm_path.read_text(encoding="utf-8")
        self.assertRegex(
            sm_src,
            r"finally\s*\{[\s\S]{0,800}?getElementById\(",
            "sanity: settings-manager.js finally null-check 仍在",
        )


if __name__ == "__main__":
    unittest.main()
