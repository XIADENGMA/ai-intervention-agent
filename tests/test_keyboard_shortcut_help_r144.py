"""按 ``?`` 弹出的键盘快捷键 cheatsheet overlay 契约。

非输入焦点时 ``?`` 打开浮层；Esc/点遮罩关闭。列出 6 条快捷键，i18n 全覆盖。
检查 JS API、``web_ui.html`` script（defer+nonce）、CSS 选择器、
locale keys、输入焦点判断、无 innerHTML、i18n 降级与 capture 阶段 keydown。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CSS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
LOCALE_ZH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "zh-CN.json"
)
LOCALE_EN = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "en.json"
)


class TestCssSelectors(unittest.TestCase):
    """main.css 含 cheatsheet 选择器，且用 var() fallback 模式。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_overlay_selector_present(self):
        self.assertIn(".aiia-kshelp-overlay {", self.css)

    def test_card_selector_present(self):
        self.assertIn(".aiia-kshelp-card {", self.css)

    def test_key_selector_present(self):
        self.assertIn(".aiia-kshelp-key {", self.css)

    def test_uses_css_variables_with_fallback(self):
        # var(--name, fallback) 回退写法
        match = re.search(r"var\(--text-primary,\s*#", self.css)
        self.assertIsNotNone(
            match,
            "CSS should use var(--text-primary, #fallback) pattern "
            "for portable theming",
        )

    def test_responsive_breakpoint_present(self):
        # @media 480 下卡片 padding 收紧（与 quick-phrases-mobile 同款）
        self.assertRegex(
            self.css,
            r"@media\s*\(max-width:\s*480px\)\s*\{[^}]*\.aiia-kshelp-card\s*\{",
            "CSS must define a 480px responsive collapse",
        )


class TestI18nCoverage(unittest.TestCase):
    """zh-CN、en 和 pseudo locale 都含 ``shortcuts.*`` 的这几个 key（见 ``expected_new_keys``）。"""

    expected_new_keys = {
        "shortcuts.helpSubtitle",
        "shortcuts.helpEscHint",
        "shortcuts.submitCtrlEnter",
        "shortcuts.submitEnter",
        "shortcuts.newline",
    }

    def _load_flat(self, path: Path) -> set[str]:
        data: object = json.loads(path.read_text(encoding="utf-8"))
        flat: set[str] = set()

        def walk(prefix: str, obj: object) -> None:
            if isinstance(obj, dict):
                items = obj.items()  # type: ignore[var-annotated]
                for k, v in items:
                    key_str = str(k)
                    walk(f"{prefix}.{key_str}" if prefix else key_str, v)
            else:
                flat.add(prefix)

        walk("", data)
        return flat

    def test_zh_cn_has_new_keys(self):
        flat = self._load_flat(LOCALE_ZH)
        for k in self.expected_new_keys:
            self.assertIn(k, flat, f"zh-CN missing {k}")

    def test_en_has_new_keys(self):
        flat = self._load_flat(LOCALE_EN)
        for k in self.expected_new_keys:
            self.assertIn(k, flat, f"en missing {k}")

    def test_legacy_keys_still_present(self):
        # 复用既有 helpTitle / showHelp / closeModal 不应被删
        for path in (LOCALE_ZH, LOCALE_EN):
            flat = self._load_flat(path)
            for k in (
                "shortcuts.helpTitle",
                "shortcuts.showHelp",
                "shortcuts.closeModal",
            ):
                self.assertIn(k, flat, f"must reuse legacy key {k} in {path.name}")


if __name__ == "__main__":
    unittest.main()
