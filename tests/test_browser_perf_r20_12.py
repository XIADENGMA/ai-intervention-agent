"""Web UI 浏览器侧三项优化：mathjax ``defer``、首屏内联 locale、``compressImage`` 用 ``createImageBitmap``。

源文本 grep、单元调用、Flask 渲染 E2E、内联 locale 的 ``<`` → ``\\u003c`` 转义（防 ``</script>`` XSS）。
回退同步 mathjax 会拖慢 head；去掉内联会多一次 locale fetch；回到 ``new Image()`` 同步解码会拖慢大图压缩。

After the cutover the page script of this feature is gone. This file keeps the tests of the files that stay.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


def _strip_html_comments(html: str) -> str:
    return re.sub(r"<!--.*?-->", "", html, flags=re.DOTALL)


# mathjax-loader defer


class TestMathjaxLoaderDefer(unittest.TestCase):
    """``mathjax-loader.js`` 必须 ``defer``，不阻塞 HTML head 解析。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.html = WEB_UI_HTML.read_text(encoding="utf-8")
        cls.html_no_comments = _strip_html_comments(cls.html)

    def test_mathjax_loader_script_has_defer(self) -> None:
        """mathjax-loader.js 标签必须带 ``defer`` 属性。

        若回退到同步加载（无 defer / async），head 解析会阻塞至少 5-10 ms，
        且会延后所有后续 ``defer`` 脚本的下载窗口（虽然现代浏览器有预扫描，
        但首字节时机仍可观测）。
        """
        pattern = re.compile(
            r"""<script[^>]*\bdefer\b[^>]*src=["']/static/js/mathjax-loader\.js\?v=\{\{\s*mathjax_loader_version\s*\}\}["']""",
        )
        match = pattern.search(self.html_no_comments)
        self.assertIsNotNone(
            match,
            msg=(
                "mathjax-loader.js 必须带 `defer` 属性。"
                "若回退到 sync，head 解析会被阻塞至少 5-10 ms。"
            ),
        )

    def test_mathjax_loader_appears_before_other_defers(self) -> None:
        """mathjax-loader.js 在 ``defer`` 顺序中必须仍是第一个。

        ``defer`` 脚本按 HTML 出现顺序执行；mathjax-loader.js 设置
        ``window.MathJax`` config + ``window.hasMathContent`` helper，必须
        先于 marked.js / app.js 等可能调用 ``loadMathJaxIfNeeded`` 的脚本执行。
        """
        positions = [
            (
                m.group(1),
                m.start(),
            )
            for m in re.finditer(
                r"""<script[^>]*\bdefer\b[^>]*src=["']/static/js/([^"']+)["']""",
                self.html_no_comments,
            )
        ]
        self.assertTrue(
            positions,
            msg="模板里至少要有一个 defer 脚本（这个测试基础假设）",
        )
        first_defer_name, _ = positions[0]
        first_defer_name = first_defer_name.split("?", 1)[0]
        self.assertEqual(
            first_defer_name,
            "mathjax-loader.js",
            msg=(
                "mathjax-loader.js 必须是第一个 defer 脚本。"
                f"当前第一个 defer 是 `{first_defer_name}` —— "
                "这意味着在它之前执行的脚本无法读到 window.MathJax / "
                "window.hasMathContent 等全局符号。"
            ),
        )


class TestTemplateInlineLocaleSourceInvariants(unittest.TestCase):
    """``templates/web_ui.html`` 必须按契约注入并转义 inline locale。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.html = WEB_UI_HTML.read_text(encoding="utf-8")

    def test_template_has_inline_locale_block(self) -> None:
        """模板必须包含 ``{% if inline_locale_json %}`` 注入块。"""
        self.assertIn(
            "inline_locale_json",
            self.html,
            msg="模板必须接收 inline_locale_json context 变量",
        )
        self.assertIn(
            "window._AIIA_INLINE_LOCALE",
            self.html,
            msg="模板必须把 locale 注入到 window._AIIA_INLINE_LOCALE 全局",
        )
        self.assertIn(
            "window._AIIA_INLINE_LOCALE_LANG",
            self.html,
            msg="模板必须同时声明 locale 对应的 lang 标识，i18n 才能 registerLocale 正确",
        )

    def test_template_xss_escapes_lt_in_inline_locale(self) -> None:
        """模板必须把 inline locale 中的 ``<`` 转义为 ``\\u003c``，防御 ``</script>`` XSS。"""
        # 找到模板里实际注入 inline_locale_json 的那一行
        match = re.search(
            r"window\._AIIA_INLINE_LOCALE\s*=\s*\{\{\s*inline_locale_json[^}]*\}\}",
            self.html,
        )
        self.assertIsNotNone(
            match,
            msg=(
                "模板必须用 `window._AIIA_INLINE_LOCALE = {{ inline_locale_json... }}` 注入。"
            ),
        )
        assert match is not None
        injection_line = match.group(0)
        self.assertIn(
            ".replace('<', '\\\\u003c')",
            injection_line,
            msg=(
                "inline locale 注入必须用 `.replace('<', '\\u003c')` "
                "防御 `</script>` 子串过早关闭脚本块（XSS 防御标准做法）。"
            ),
        )

    def test_template_inline_locale_block_uses_safe_filter(self) -> None:
        """注入语法必须用 ``|safe``，否则 ``{`` 被自动转义就破坏 JSON。"""
        match = re.search(
            r"window\._AIIA_INLINE_LOCALE\s*=\s*\{\{[^}]*\}\}",
            self.html,
        )
        self.assertIsNotNone(match)
        assert match is not None
        self.assertIn("|safe", match.group(0))


if __name__ == "__main__":
    unittest.main()
