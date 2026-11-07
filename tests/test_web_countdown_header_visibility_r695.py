"""R695 回归护栏：Web 端倒计时控件可见性 + 冻结语义。

背景（运行时验证发现的两个缺陷）：

1. **控件永久不可见**：``#task-header-chip``、``+60s`` 延长按钮、冻结按钮
   的 DOM 锚点全部位于 ``.header-info-container`` 内，而 ``main.css`` 曾对
   该容器无条件 ``display: none``——三个功能在 Web 端永远不可见（仅
   VS Code 端可用），与 README 宣称的两端一致不符。
2. **冻结即自动提交**：冻结成功路径只把 countdown 条目的
   ``remaining/timeout`` 置 0 但保留条目；同时 ``loadTaskDetails`` 与新任务
   路径会为 ``auto_resubmit_timeout <= 0`` 的任务以 remaining=0 重建倒计时。
   两者叠加导致下一个 1Hz tick 触发 ``autoSubmitTask``——点击冻结的任务在
   约 1-2 秒内被自动提交，与冻结语义完全相反。

本文件锁定修复后的源码形态，防止未来重构倒退。R978（用户决定 2）删掉了冻结按钮
和它的点击处理；通过 API 冻结的任务仍由下面的启动守卫和热更新兜底分支保证页面不再
为它计时、不自动提交。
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
    """R700：头部信息行经用户决策整行下线（与标签页圆环信息重复）。

    与 R695 的历史区别：R695 修的是「误藏在售功能」（当时 +60s/冻结
    按钮是在售功能却被祖先 display:none 遮蔽）；R699 按用户决策下线
    按钮；R700 用户进一步确认 chip/倒计时文字与标签页圆环重复，整行
    有意隐藏；R999 / R1000 把藏着的 chip 和整行连同脚本一起删掉。本测试锁定
    “整行已不存在”，防止未来把它当作 R695 式事故误"修复"回来。
    """

    def setUp(self) -> None:
        self.css = CSS_PATH.read_text(encoding="utf-8")

    def test_the_retired_header_row_is_gone(self) -> None:
        """R1000：R700 起有意隐藏的整行已删除（任务 ID 在标签页，倒计时在圆环），不会再被当成事故“修”回来。"""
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
    """R999：R699 / R700 起被藏起来的 chip 已删除，``header_label`` 只用作标签页的名字。"""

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
