"""Web 倒计时与冻结语义：冻结任务不得自动提交。

锁 ``startTaskCountdown`` 对 ``timeout <= 0`` 的守卫、热更新移除已冻结倒计时、
已下线的头部信息行与 chip 不再被误恢复。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
JS_PATH = STATIC_DIR / "js" / "multi_task.js"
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


class TestStartCountdownGuardsDisabledTimeout(unittest.TestCase):
    """所有 startTaskCountdown 调用点必须先排除 timeout <= 0 的任务。"""

    def setUp(self) -> None:
        self.js = JS_PATH.read_text(encoding="utf-8")

    def test_load_task_details_guard(self) -> None:
        """新任务与 loadTaskDetails 路径：显式禁用的任务不得重建倒计时。"""
        pattern = re.compile(
            r"TimeoutDisabled =\s*\n?\s*"
            r"typeof task\.auto_resubmit_timeout === \"number\" &&\s*\n?\s*"
            r"task\.auto_resubmit_timeout <= 0"
        )
        self.assertGreaterEqual(
            len(pattern.findall(self.js)),
            2,
            "新任务路径与 loadTaskDetails 路径都必须带显式禁用守卫",
        )
        self.assertIn("!addedTimeoutDisabled", self.js)
        self.assertIn("!detailsTimeoutDisabled", self.js)

    def test_hot_reload_fallback_still_clears_disabled(self) -> None:
        """热更新兜底路径保留「禁用则清理倒计时」分支。
        定位改用代码特征（旧实现以注释行为锚，注释已清理）。"""
        idx = self.js.find("if (total <= 0) {")
        self.assertGreater(idx, 0)
        snippet = self.js[idx : idx + 200]
        self.assertIn("_clearTaskCountdown(task.task_id)", snippet)


if __name__ == "__main__":
    unittest.main()
