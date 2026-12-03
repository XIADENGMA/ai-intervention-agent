"""Web UI 与 VS Code webview 须在根 ``<html>`` 上设置 ``dir``，且 ``setLang`` 同步更新。

静态检查模板、Jinja 上下文与 ``i18n.js``；RTL 语言前缀落在白名单内。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
VSCODE_I18N_JS = ROOT / "packages" / "vscode" / "i18n.js"
VSCODE_WEBVIEW_TS = ROOT / "packages" / "vscode" / "webview.ts"


class TestTemplateDir:
    def test_web_ui_template_has_explicit_dir_attribute(self):
        """templates/web_ui.html 的 <html> 根元素必须同时声明 lang 和 dir。"""
        html = TEMPLATE.read_text(encoding="utf-8")
        match = re.search(r"<html\s+([^>]+)>", html)
        assert match, "templates/web_ui.html 找不到 <html ...> 开标签"
        attrs = match.group(1)
        assert "lang=" in attrs, "<html> 缺少 lang 属性"
        assert "dir=" in attrs, "<html> 缺少 dir 属性（无障碍 + RTL 准备）"


class TestVSCodeI18nJsLangDir:
    """packages/vscode/i18n.js::setLang 必须同时更新 lang + dir，
    不能因为是 webview 就跳过（之前版本这里连 lang 都没更新）。"""

    def test_setLang_updates_both(self):
        src = VSCODE_I18N_JS.read_text(encoding="utf-8")
        m = re.search(r"function\s+setLang\s*\([^)]*\)\s*\{([\s\S]*?)\n\s*\}\n", src)
        assert m, "找不到 setLang 函数"
        body = m.group(1)
        assert ".lang" in body and ".dir" in body, "setLang 必须同时更新 lang 和 dir"
        # webview 环境 document 必然存在，但测试环境下守护 try/catch 要在，
        # 避免 Node 侧单测 require 这份 js 时炸在 document 访问上。
        assert "typeof document" in body, (
            "setLang 缺少 DOM 可用性守护（typeof document）"
        )


class TestWebviewTsInjection:
    """packages/vscode/webview.ts HTML 模板注入必须带 dir。"""

    def test_webview_template_injects_html_dir(self):
        src = VSCODE_WEBVIEW_TS.read_text(encoding="utf-8")
        assert "htmlDir" in src, "webview.ts 未计算 htmlDir"
        assert re.search(r'dir="\$\{htmlDir\}"', src), (
            "webview.ts 模板未写出 dir=${htmlDir}"
        )
        for prefix in ("ar", "he", "fa", "ur"):
            # Quote-agnostic：Prettier 把数组字面量 ['ar', ...] 改写成
            # ["ar", ...] 后旧的 single-quote-only 检查会 false-fail；
            # 真正要锁的是「白名单包含这个前缀」，引号风格无关。
            assert re.search(rf"['\"]{re.escape(prefix)}['\"]", src), (
                f"webview.ts RTL 白名单缺少 {prefix!r}"
            )
