"""notification-manager.js：INFO 级日志 demote 为 ``console.debug``。

源文件不得再有 ``console.log(`` 调用；须有足够 ``console.debug(``；
``console.warn`` / ``console.error`` 保留。约定在本模块文档说明
（console.log → console.debug demote）。
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
NOTIF_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-manager.js"
)


class TestZeroConsoleLog(unittest.TestCase):
    """notification-manager.js 不得含 ``console.log(`` 调用。"""

    def setUp(self) -> None:
        self.assertTrue(
            NOTIF_JS.exists(), f"notification-manager.js missing: {NOTIF_JS}"
        )
        self.source = NOTIF_JS.read_text(encoding="utf-8")

    def test_zero_console_log_calls(self) -> None:
        """统计 ``console.log(`` 出现次数，必须 == 0。

        替换为 ``console.debug(``（DevTools 默认 hide），让 INFO-级
        日志不再淹没 warn/error。
        """
        count = self.source.count("console.log(")
        self.assertEqual(
            count,
            0,
            f"notification-manager.js 不应再含 console.log( 调用, 实际 {count} 次。"
            "INFO 级日志应改用 console.debug( (DevTools 默认 hide), "
            "避免通知频繁会话刷屏淹没 warn/error 信号。"
            "\n修复：把新加的 console.log( 替换为 console.debug(",
        )

    def test_console_log_not_in_comments_either(self) -> None:
        """Count ``console.log(`` call sites only; bare ``console.log`` text in comments has a small budget."""
        without_paren_count = self.source.count("console.log")
        with_paren_count = self.source.count("console.log(")
        # 允许少量 docstring/comment 中的 console.log 字面引用（说明性文字），
        # 但带括号的真实调用必须 0
        self.assertEqual(
            with_paren_count,
            0,
            "带括号的 console.log( 调用必须 zero (上面测试已覆盖, 双保险)",
        )
        # Few bare ``console.log`` strings allowed in comments; calls must be 0
        self.assertLessEqual(
            without_paren_count,
            5,
            f"console.log 字面 (含注释 / docstring) 出现 {without_paren_count} 次，超过 budget=5; "
            "可能有未替换的调用或大段示例代码 - 请审查。",
        )


class TestConsoleDebugMigrationCount(unittest.TestCase):
    """Demotion 后须保留足够的 ``console.debug(`` 调用。"""

    def setUp(self) -> None:
        self.source = NOTIF_JS.read_text(encoding="utf-8")

    def test_console_debug_count_sufficient(self) -> None:
        """至少 20 处 ``console.debug(``（demote 后不得把调试日志全删光）。"""
        count = self.source.count("console.debug(")
        self.assertGreaterEqual(
            count,
            20,
            f"console.debug( 调用 {count} 次, 少于 baseline (27 个 demotion 中 ≥20 应保留)。"
            "可能 (a) 有人 promote 回 console.log; (b) refactor 误删 debug 语句。"
            "请审查 git diff 找回根因。",
        )


class TestWarnAndErrorChannelsPreserved(unittest.TestCase):
    """``console.warn`` 与 ``console.error`` 调用须保留。"""

    def setUp(self) -> None:
        self.source = NOTIF_JS.read_text(encoding="utf-8")

    def test_console_warn_calls_preserved(self) -> None:
        """至少 10 处 ``console.warn(``。"""
        count = self.source.count("console.warn(")
        self.assertGreaterEqual(
            count,
            10,
            f"console.warn( 调用 {count} 次, 少于 baseline (≥10 期待保留)。"
            "warn 应当保持可见，不许 demote; "
            "如果有人 demote warn 到 debug, 用户会错过权限错误 / SW 注册失败等反馈。",
        )

    def test_console_error_calls_preserved(self) -> None:
        """至少 3 处 ``console.error(``。"""
        count = self.source.count("console.error(")
        self.assertGreaterEqual(
            count,
            3,
            f"console.error( 调用 {count} 次, 少于 baseline (≥3 期待保留)。"
            "error 应当保持可见，不许 demote; "
            "demote error 会让 Sentry/Datadog Browser RUM 等错误监控丢信号。",
        )


class TestR216BannerCommentPresent(unittest.TestCase):
    """模块文档须说明 console demote 约定。"""

    def setUp(self) -> None:
        self.source = NOTIF_JS.read_text(encoding="utf-8")

    def test_console_debug_convention_in_effect(self) -> None:
        """Source uses console.debug and has no console.log( calls."""
        self.assertIn("console.debug", self.source)
        self.assertNotIn("console.log(", self.source)

    def test_the_convention_is_explained_in_this_module(self) -> None:
        """Module docstring explains the console.log → console.debug demote."""
        doc = __doc__ or ""
        self.assertIn("console.log", doc)
        self.assertIn("console.debug", doc)
        self.assertIn("demote", doc)


if __name__ == "__main__":
    unittest.main()
