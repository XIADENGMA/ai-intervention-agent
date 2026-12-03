"""Web 倒计时与冻结语义：冻结任务不得自动提交。

锁 ``startTaskCountdown`` 对 ``timeout <= 0`` 的守卫、热更新移除已冻结倒计时、
已下线的头部信息行与 chip 不再被误恢复。

The Rust cutover removed the Python code that this file tested. Only the checks that the retired header row and chip stay gone remain. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
CSS_PATH = STATIC_DIR / "css" / "main.css"
HTML_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


class TestHeaderContainerIntentionallyRetired(unittest.TestCase):
    """头部信息行已删除（任务 ID 与倒计时在标签页圆环）；不得误恢复。"""

    def setUp(self) -> None:
        self.css = CSS_PATH.read_text(encoding="utf-8")

    def test_the_retired_header_row_is_gone(self) -> None:
        """模板与 CSS 中不再存在 header-info 相关锚点。"""
        html = HTML_PATH.read_text(encoding="utf-8")
        for name in (
            "header-info-container",
            "task-id-container",
            "countdown-container",
        ):
            with self.subTest(name=name):
                self.assertNotIn(name, html)
                self.assertNotIn("." + name, self.css)


class TestTheHeaderChipIsGone(unittest.TestCase):
    """task-header-chip 已删除；``header_label`` 仅用于标签页标题。"""

    def test_no_chip_anchor_is_left(self) -> None:
        html = HTML_PATH.read_text(encoding="utf-8")
        self.assertNotIn("task-header-chip", html)


if __name__ == "__main__":
    unittest.main()
