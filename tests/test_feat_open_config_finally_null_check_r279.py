"""After ``await``, ``openConfigFileInIde()`` must re-query the config button before touching DOM.

Stale ``btn`` in ``finally`` can throw and hide error toasts (same class of bug as
``submitFeedback`` null-guards). Meta-lint whitelists known-safe ``finally`` blocks in ``static/js``.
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
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"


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


class TestOpenConfigFinallyNullCheck(unittest.TestCase):
    """``openConfigFileInIde()`` finally must re-query the button and null-guard."""

    src = SETTINGS_MANAGER_JS.read_text(encoding="utf-8")

    def test_open_config_function_exists(self) -> None:
        self.assertRegex(
            self.src,
            r"async\s+openConfigFileInIde\s*\(\s*\)\s*\{",
            "``openConfigFileInIde()`` 函数必须存在",
        )

    def _extract_finally_body(self) -> str:
        body = _extract_function_body(
            self.src, r"async\s+openConfigFileInIde\s*\(\s*\)\s*"
        )
        finally_match = re.search(
            r"\}\s*finally\s*\{(.*?)^\s*\}\s*$",
            body,
            re.DOTALL | re.MULTILINE,
        )
        assert finally_match is not None, "``openConfigFileInIde()`` 必须有 finally 块"
        return finally_match.group(1)

    def test_finally_block_does_not_use_stale_btn(self) -> None:
        """finally 块里不能直接 ``btn.disabled = ...``（应改用重新 query 的
        ``btnNow``）。"""
        finally_body = self._extract_finally_body()
        self.assertNotRegex(
            finally_body,
            r"^\s*btn\.disabled\s*=",
            "``openConfigFileInIde()`` finally 块不能直接 "
            "``btn.disabled = originalDisabled;``。"
            "必须重新 ``getElementById`` 拿 fresh reference + null check 兜底。",
        )

    def test_finally_block_requeries_button(self) -> None:
        """finally 块里必须有 ``getElementById("open-config-file-btn")``
        re-query。"""
        finally_body = self._extract_finally_body()
        self.assertIn(
            'getElementById("open-config-file-btn")',
            finally_body,
            'finally 块必须重新 ``getElementById("open-config-file-btn")`` '
            "获取 fresh reference (await 后 DOM 可能被 SSE re-render 替换)",
        )

    def test_finally_block_null_guards_requeried_button(self) -> None:
        """finally 块必须 ``if (btnNow)`` 或类似 null check 兜底。"""
        finally_body = self._extract_finally_body()
        self.assertRegex(
            finally_body,
            r"if\s*\(\s*btnNow\s*\)",
            "finally 块的 re-queried ``btnNow`` 必须 ``if (btnNow)`` "
            "null check (DOM 已不在时静默跳过)",
        )


class TestAppJsStillFixed(unittest.TestCase):
    """``submitFeedback`` finally still null-checks ``submitBtn``."""

    src = APP_JS.read_text(encoding="utf-8")

    def test_app_js_submit_finally_still_has_null_check(self) -> None:
        """``submitFeedback`` finally must keep ``if (submitBtn)``."""
        self.assertRegex(
            self.src,
            r"const\s+submitBtn\s*=\s*document\.getElementById\(\s*\"submit-btn\"\s*\)\s*;\s*if\s*\(\s*submitBtn\s*\)",
            "sanity: ``app.js::submitFeedback()`` 仍须有 "
            '``const submitBtn = document.getElementById("submit-btn"); '
            "if (submitBtn) {{ ... }}`` 兜底，防止 finally 块里未判空的 DOM 访问回退。",
        )


class TestFinallyBlockMetaLint(unittest.TestCase):
    """Scan ``static/js`` ``finally`` blocks for unguarded DOM access after ``await``."""

    def test_async_function_finally_blocks_audit(self) -> None:
        """Each DOM-touching ``finally`` block must match the whitelist or fail."""
        js_dir = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
        # 白名单：(file_name, signature) 表示已知 safe 或已修复。
        # marker 一律用 finally 块内的代码特征（注释锚点已按维护者
        # 决策清理，不再可用作标识）。
        whitelist = {
            "settings-manager.js": [
                "this._initPromise = null",
                "this._backendSyncPromise = null",
                "resetFileInput(target)",
                "if (btnNow)",  # openConfigFileInIde finally guard
                "removeChild(ta)",
                "this._languagePersistPromise = null",
                "this._feedbackConfigSavePromise = null",
            ],
            "app.js": [
                "if (submitBtn)",  # submitFeedback finally guard
                "_closeRequestInFlight = false",  # closeInterface finally: a flag, no DOM
            ],
            # dom-security copy fallback: removes helper textarea with null checks.
            "dom-security.js": ["if (helper && helper.parentNode)"],
            "i18n.js": ["seen.delete", "delete _pendingLoads"],  # safe (no DOM)
            "multi_task.js": [
                "clearTimeout",
                "tasksPollAbortController",
                "setTimeout",
                # feedback-counter: null-guards API only, no DOM.
                "refreshFeedbackCharCounter",
            ],
            # timbre.js: timer cleanup in finally, no DOM.
            "notification-manager.js": [
                "permissionRequestPromise",
                "clearTimeout(timer)",
            ],
        }

        # 扫所有 .js（排除 .min.js 和 vendor 第三方库）
        vendor_files = {
            "tex-mml-chtml.js",  # MathJax 3rd-party，不在我们控制范围
            # marked 3rd-party（npm 的 UMD 构建原样拷贝，``static/js/marked.js``）；
            # 18.x 的构建里有编译器生成的 ``try{...}finally{...}``，不是我们的 DOM 代码。
            "marked.js",
        }
        violations: list[str] = []
        for js_file in sorted(js_dir.glob("*.js")):
            if js_file.name.endswith(".min.js"):
                continue
            if js_file.name in vendor_files:
                continue
            content = js_file.read_text(encoding="utf-8")
            # 找所有 finally 块
            finally_matches = re.finditer(
                r"\}\s*finally\s*\{",
                content,
            )
            for fm in finally_matches:
                # 取 finally 后 600 chars 作为 block body sample
                block_sample = content[fm.start() : fm.start() + 600]
                expected_markers = whitelist.get(js_file.name, [])
                if not any(marker in block_sample for marker in expected_markers):
                    # 此 finally 块没有任何白名单 marker → 疑似新 finally 模式
                    line_no = content[: fm.start()].count("\n") + 1
                    violations.append(
                        f"{js_file.name}:{line_no} — finally 块没有任何白名单 "
                        f"marker ({expected_markers})，可能是新的 "
                        "class bug。请审查并：(a) 加 null guard，(b) 添加 "
                        "anchor 注释，或 (c) 更新本测试白名单"
                    )

        self.assertEqual(
            len(violations),
            0,
            "meta-lint failure:\n  " + "\n  ".join(violations),
        )


if __name__ == "__main__":
    unittest.main()
