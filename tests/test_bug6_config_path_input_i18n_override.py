"""Web 设置页「当前配置文件路径」输入框在路径回填后不得被 i18n 盖回 Loading。

``config-file-path`` 带 ``data-i18n-value="page.loading"``。``i18n.js`` init 可能
两次 ``translateDOM()``；若 ``fetchFeedbackPromptsFresh`` 在两次之间写入真实路径，
第二次翻译会把 value 改回 Loading。

``multi_task.js`` 与 ``settings-manager.js`` 在写入路径后必须 ``removeAttribute('data-i18n-value')``。
静态扫描锁住该不变量。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


class TestHtmlInitialAttribute(unittest.TestCase):
    """初始 HTML 仍保留 ``data-i18n-value="page.loading"``，首屏占位文案需要它翻译。"""

    def test_initial_attribute_present(self) -> None:
        html = _read(WEB_UI_HTML)
        self.assertRegex(
            html,
            r'id="config-file-path"[^>]*data-i18n-value="page\.loading"',
            "config-file-path input 必须保留 data-i18n-value='page.loading' 作为首屏占位翻译；"
            "JS 写入真实路径后才会移除该属性，所以不要改 HTML",
        )


if __name__ == "__main__":
    unittest.main()
