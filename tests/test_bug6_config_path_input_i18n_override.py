"""Web 设置页「当前配置文件路径」输入框在路径回填后不得被 i18n 盖回 Loading。

``config-file-path`` 带 ``data-i18n-value="page.loading"``。``i18n.js`` init 可能
两次 ``translateDOM()``；若 ``fetchFeedbackPromptsFresh`` 在两次之间写入真实路径，
第二次翻译会把 value 改回 Loading。

``multi_task.js`` 与 ``settings-manager.js`` 在写入路径后必须 ``removeAttribute('data-i18n-value')``。
静态扫描锁住该不变量。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MULTI_TASK_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
)
SETTINGS_MANAGER_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _strip_js_comments(source: str) -> str:
    """剥除 JS 单行/块注释，避免误命中文档字面量。"""
    out: list[str] = []
    i = 0
    n = len(source)
    in_string: str | None = None
    in_line = False
    in_block = False
    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""
        if in_line:
            if ch == "\n":
                in_line = False
                out.append(ch)
        elif in_block:
            if ch == "*" and nxt == "/":
                in_block = False
                i += 1
        elif in_string is not None:
            out.append(ch)
            if ch == "\\":
                if i + 1 < n:
                    out.append(source[i + 1])
                    i += 1
            elif ch == in_string:
                in_string = None
        else:
            if ch == "/" and nxt == "/":
                in_line = True
                i += 1
            elif ch == "/" and nxt == "*":
                in_block = True
                i += 1
            elif ch in ('"', "'", "`"):
                in_string = ch
                out.append(ch)
            else:
                out.append(ch)
        i += 1
    return "".join(out)


class TestHtmlInitialAttribute(unittest.TestCase):
    """初始 HTML 仍保留 ``data-i18n-value="page.loading"``，首屏占位文案需要它翻译。"""

    def test_initial_attribute_present(self) -> None:
        html = _read(WEB_UI_HTML)
        self.assertRegex(
            html,
            r'id="config-file-path"[^>]*data-i18n-value="page\.loading"',
            "config-file-path input 必须保留 data-i18n-value='page.loading' 作为首屏占位翻译；"
            "BUG6 修复是在 JS 写入真实路径后才移除该属性，不应改 HTML",
        )


class TestMultiTaskRemovesI18nValueAfterWrite(unittest.TestCase):
    """``fetchFeedbackPromptsFresh`` 写入路径后必须立即移除 ``data-i18n-value``。"""

    def setUp(self) -> None:
        self.source = _read(MULTI_TASK_JS)
        self.clean = _strip_js_comments(self.source)

    def _extract_fn_body(self, fn_signature: str) -> str:
        idx = self.clean.find(fn_signature)
        self.assertGreaterEqual(idx, 0, f"找不到函数: {fn_signature}")
        open_brace = self.clean.find("{", idx)
        depth = 1
        i = open_brace + 1
        in_string: str | None = None
        while i < len(self.clean) and depth > 0:
            ch = self.clean[i]
            if in_string is not None:
                if ch == "\\":
                    i += 1
                elif ch == in_string:
                    in_string = None
            else:
                if ch in ('"', "'", "`"):
                    in_string = ch
                elif ch == "{":
                    depth += 1
                elif ch == "}":
                    depth -= 1
                    if depth == 0:
                        return self.clean[open_brace + 1 : i]
            i += 1
        self.fail(f"{fn_signature} 大括号未平衡")
        return ""

    def test_write_then_remove_pattern_present(self) -> None:
        body = self._extract_fn_body("async function fetchFeedbackPromptsFresh()")
        # 必须出现：el.value = data.meta.config_file 后紧跟 removeAttribute
        write_match = re.search(
            r"el\.value\s*=\s*data\.meta\.config_file\s*;?\s*"
            r"el\.removeAttribute\(\s*['\"]data-i18n-value['\"]\s*\)",
            body,
        )
        self.assertIsNotNone(
            write_match,
            "fetchFeedbackPromptsFresh 内必须出现 el.value=data.meta.config_file 紧跟"
            "el.removeAttribute('data-i18n-value')；否则 i18n retranslate 会覆盖真实路径",
        )


class TestSettingsManagerRemovesI18nValueAfterWrite(unittest.TestCase):
    """``openConfigFileInIde`` 回填路径后必须立即移除 ``data-i18n-value``。"""

    def setUp(self) -> None:
        self.source = _read(SETTINGS_MANAGER_JS)
        self.clean = _strip_js_comments(self.source)

    def test_write_then_remove_pattern_present(self) -> None:
        # 找到 pathInput.value = data.path 紧跟 removeAttribute
        match = re.search(
            r"pathInput\.value\s*=\s*data\.path\s*;?\s*"
            r"pathInput\.removeAttribute\(\s*['\"]data-i18n-value['\"]\s*\)",
            self.clean,
        )
        self.assertIsNotNone(
            match,
            "openConfigFileInIde 回填 path 后必须立即调用 "
            "pathInput.removeAttribute('data-i18n-value')，"
            "否则切换语言时 i18n retranslate 会覆盖真实路径",
        )


if __name__ == "__main__":
    unittest.main()
