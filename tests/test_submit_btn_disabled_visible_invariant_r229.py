"""``#submit-btn`` 与 ``#insert-code-btn`` 禁用态必须有可见样式。

启用规则用了 CSS ``!important`` 渐变时，inline 背景色无法表达禁用。
须有深/浅主题的 ``:disabled`` 规则（含 ``!important``）；
``enableSubmitButton`` 不得写 inline 颜色，但仍切换 ``disabled`` 属性。

The Rust cutover removed the Python code that this file tested. The tests that read the removed page script are gone. The stylesheet checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CSS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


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


if __name__ == "__main__":
    unittest.main()
