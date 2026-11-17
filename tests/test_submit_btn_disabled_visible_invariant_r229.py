"""``#submit-btn`` 与 ``#insert-code-btn`` 禁用态必须有可见样式。

启用规则用了 CSS ``!important`` 渐变时，inline 背景色无法表达禁用。
须有深/浅主题的 ``:disabled`` 规则（含 ``!important``）；
``enableSubmitButton`` 不得写 inline 颜色，但仍切换 ``disabled`` 属性。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CSS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
APP_JS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


class TestCssHasDisabledRule(unittest.TestCase):
    def test_dark_theme_disabled_selector_present(self) -> None:
        css = _read(CSS_PATH)
        self.assertRegex(
            css,
            r"#submit-btn:disabled",
            msg=(
                "main.css 必须包含 '#submit-btn:disabled' 选择器，"
                "否则启用规则的 !important 渐变会让禁用按钮视觉与启用一致 "
                "(W3C CSS cascade: author !important > inline normal)。"
            ),
        )
        self.assertRegex(
            css,
            r"#insert-code-btn:disabled",
            msg=("main.css 必须包含 '#insert-code-btn:disabled' 选择器。"),
        )

    def test_light_theme_disabled_selector_present(self) -> None:
        css = _read(CSS_PATH)
        self.assertRegex(
            css,
            r'\[data-theme="light"\]\s+#submit-btn:disabled',
            msg=(
                "浅色主题必须有 '#submit-btn:disabled' 规则，"
                "否则 light theme 下禁用按钮仍显示橙色 (CSS #d97757 !important "
                "win over inline non-important)。"
            ),
        )
        self.assertRegex(
            css,
            r'\[data-theme="light"\]\s+#insert-code-btn:disabled',
        )


class TestCssDisabledRuleHasOverride(unittest.TestCase):
    """:disabled 规则必须用 !important，否则无法 override 启用规则的 !important。"""

    def test_dark_disabled_rule_uses_important(self) -> None:
        css = _read(CSS_PATH)
        match = re.search(
            r"#submit-btn:disabled,?\s*\n?\s*#insert-code-btn:disabled\s*\{([^}]+)\}",
            css,
        )
        assert match is not None, (
            "期望深色模式合并了 #submit-btn:disabled + "
            "#insert-code-btn:disabled 一条规则；如果未来拆开，请同步更新此测试。"
        )
        block = match.group(1)
        self.assertIn(
            "!important",
            block,
            msg=(
                "深色模式 :disabled 规则必须用 !important，否则启用"
                "规则的 'background: linear-gradient(...) !important' 永远赢，禁用"
                "视觉退化为零。"
            ),
        )

    def test_light_disabled_rule_uses_important(self) -> None:
        css = _read(CSS_PATH)
        match = re.search(
            r'\[data-theme="light"\]\s+#submit-btn:disabled,?\s*'
            r'\n?\s*\[data-theme="light"\]\s+#insert-code-btn:disabled'
            r"\s*\{([^}]+)\}",
            css,
        )
        assert match is not None
        block = match.group(1)
        self.assertIn("!important", block)


class TestJsDoesNotInlineColorForButtons(unittest.TestCase):
    """app.js 不再给 #submit-btn / #insert-code-btn 写 inline background/color/cursor。"""

    def _function_body(self, name: str) -> str:
        js = _read(APP_JS_PATH)
        match = re.search(
            rf"function {re.escape(name)}\(\)\s*\{{(.*?)\n\}}",
            js,
            re.DOTALL,
        )
        assert match is not None, f"无法在 app.js 找到函数 {name}"
        return match.group(1)

    def test_enable_does_not_set_submit_btn_inline_color(self) -> None:
        body = self._function_body("enableSubmitButton")
        forbidden_patterns = [
            r"submitBtn\.style\.backgroundColor",
            r"submitBtn\.style\.color",
            r"submitBtn\.style\.cursor",
        ]
        for pat in forbidden_patterns:
            self.assertNotRegex(
                body,
                pat,
                msg=(
                    f"enableSubmitButton 不能再写 inline {pat}——"
                    "CSS :disabled 规则已接管禁用视觉，inline non-important 在 CSS "
                    "!important 面前永远输，这里写了也只是死代码，但读起来误导后人 "
                    "(让人以为 JS 才是禁用降级的真相)。"
                ),
            )

    def test_enable_does_not_set_insert_btn_inline_color(self) -> None:
        body = self._function_body("enableSubmitButton")
        forbidden_patterns = [
            r"insertBtn\.style\.backgroundColor",
            r"insertBtn\.style\.color",
            r"insertBtn\.style\.cursor",
        ]
        for pat in forbidden_patterns:
            self.assertNotRegex(body, pat)


class TestJsStillTogglesDisabledAttribute(unittest.TestCase):
    """删 inline color 时不能顺手删掉 .disabled 切换，否则按钮仍能被点击。"""

    def _function_body(self, name: str) -> str:
        js = _read(APP_JS_PATH)
        match = re.search(
            rf"function {re.escape(name)}\(\)\s*\{{(.*?)\n\}}",
            js,
            re.DOTALL,
        )
        assert match is not None
        return match.group(1)

    def test_enable_sets_submit_disabled_false(self) -> None:
        body = self._function_body("enableSubmitButton")
        self.assertRegex(body, r"submitBtn\.disabled\s*=\s*false")

    def test_enable_sets_insert_disabled_false(self) -> None:
        body = self._function_body("enableSubmitButton")
        self.assertRegex(body, r"insertBtn\.disabled\s*=\s*false")


class TestFeedbackTextareaInlineStyleRemovedByR234(unittest.TestCase):
    """``feedback-text`` 禁用样式在 CSS；JS 不得再写 textarea inline 颜色。"""

    def _function_body(self, name: str) -> str:
        js = _read(APP_JS_PATH)
        match = re.search(
            rf"function {re.escape(name)}\(\)\s*\{{(.*?)\n\}}",
            js,
            re.DOTALL,
        )
        assert match is not None
        return match.group(1)

    def test_enable_does_not_inline_feedback_text_color(self) -> None:
        body = self._function_body("enableSubmitButton")
        forbidden = [
            r"feedbackText\.style\.backgroundColor",
            r"feedbackText\.style\.color",
            r"feedbackText\.style\.cursor",
        ]
        for pat in forbidden:
            self.assertNotRegex(
                body,
                pat,
                msg=(
                    f"enableSubmitButton 不能再写 inline {pat}；"
                    "禁用视觉应在 CSS .feedback-textarea:disabled（深+浅两套）。"
                    "inline 写法会在浅色主题引入 dark-theme-only hex 导致错位，"
                    "与 submit 按钮同类 bug 相同。"
                ),
            )

    def test_enable_still_sets_disabled_false(self) -> None:
        body = self._function_body("enableSubmitButton")
        self.assertRegex(body, r"feedbackText\.disabled\s*=\s*false")


if __name__ == "__main__":
    unittest.main()
