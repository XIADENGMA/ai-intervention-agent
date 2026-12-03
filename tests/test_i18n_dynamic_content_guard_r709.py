"""``translateDOM`` must not overwrite JS-written dynamic text.

``translateDOM`` sets ``textContent`` from ``data-i18n*`` on every pass
(language change and async locale load). Dynamic fields must drop or resync
those attributes before writing real content (description, placeholder,
custom sound status, clipboard hints). Countdown copy is script-only, not
``data-i18n`` in the template.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


class TestDescriptionRenderStripsI18nAttr(unittest.TestCase):
    """两个 prompt 渲染入口都必须在写入前摘掉 data-i18n。"""

    def test_description_template_keeps_loading_placeholder(self) -> None:
        # 初始占位「加载中…」仍需跟随语言；data-i18n 保留在模板里，
        # 由渲染入口在写入真实内容时摘除。
        template = TEMPLATE.read_text(encoding="utf-8")
        idx = template.find('id="description"')
        self.assertGreater(idx, 0)
        snippet = template[max(0, idx - 200) : idx + 200]
        self.assertIn('data-i18n="page.loading"', snippet)


class TestCountdownTextHasNoI18nAttr(unittest.TestCase):
    """模板不再有 #countdown-text；倒计时文案由脚本写入标签圆环。"""

    def test_template_has_no_countdown_text(self) -> None:
        template = TEMPLATE.read_text(encoding="utf-8")
        self.assertNotIn('id="countdown-text"', template)
        self.assertNotIn('data-i18n="page.countdown"', template)


if __name__ == "__main__":
    unittest.main()
