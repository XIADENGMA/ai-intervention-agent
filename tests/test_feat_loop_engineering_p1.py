"""Loop engineering contracts: Task fields, persistence, HTTP APIs, and loop history.

字段：5 个可选字段、normalize、快照 round-trip、任务 API、``/api/config``、MCP 签名。
界面只剩 tab 上的 ``iteration_label``；大块循环卡片已移除（另有测试守护）。
台账：完成轮次台账、有界（50 轮 / 20 loop）、``GET /api/loops``。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
VSCODE_DIR = REPO_ROOT / "packages" / "vscode"
WEBVIEW_UI_JS = VSCODE_DIR / "webview-ui.js"
WEBVIEW_CSS = VSCODE_DIR / "webview.css"


class TestTabIterationBadge(unittest.TestCase):
    """tab 上的 ``iteration_label`` 徽标：Web 与 VS Code 各一份，仍然存在。"""

    def test_web_badge_style_defined(self) -> None:
        self.assertIn(".task-tab-iter", MAIN_CSS.read_text(encoding="utf-8"))

    def test_webview_tab_renders_the_iteration_label(self) -> None:
        src = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        self.assertIn("task-tab-iter", src)
        self.assertIn("task.iteration_label", src)

    def test_webview_badge_style_defined(self) -> None:
        self.assertIn(".task-tab-iter", WEBVIEW_CSS.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
