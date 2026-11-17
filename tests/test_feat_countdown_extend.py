"""feat-countdown-extend：``POST /api/tasks/<id>/extend`` 与 Task 延长语义。

单向延长：每 task 最多 3 次，每次 +[10,300]s；UI 按钮已移除，输入延长与 API 仍可用。
``extends_used`` 在 Task 上；路由带限流与错误码；列表/export 暴露 extends 字段。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TASK_QUEUE_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "task_queue.py"
TASK_ROUTE_PY = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "task.py"
)


# ============================================================
# A. Task model: extends_used + extend_deadline
# ============================================================
class TestTaskModelExtendsUsed(unittest.TestCase):
    def setUp(self) -> None:
        self.src = TASK_QUEUE_PY.read_text(encoding="utf-8")

    def test_extends_used_field_declared(self) -> None:
        self.assertRegex(
            self.src,
            r"extends_used:\s*int\s*=\s*0",
            "Task model 必须有 extends_used: int = 0 字段",
        )

    def test_extend_deadline_method_defined(self) -> None:
        self.assertIn(
            "def extend_deadline",
            self.src,
            "Task 必须有 extend_deadline 方法",
        )

    def test_extend_returns_tuple_success_error(self) -> None:
        """方法签名必须是 ``-> tuple[bool, str | None]``，让 caller
        能区分"被拒绝的原因"。"""
        m = re.search(
            r"def extend_deadline\([^)]+\)\s*->\s*([^:]+):",
            self.src,
        )
        self.assertIsNotNone(m, "未找到 extend_deadline 签名")
        assert m is not None
        return_type = m.group(1).strip()
        self.assertIn("tuple", return_type.lower())
        self.assertIn("bool", return_type.lower())
        # str 或 None
        self.assertTrue(
            "str" in return_type or "None" in return_type,
            f"返回类型必须含 str/None 用于错误码：实际 {return_type}",
        )


# Task.extend_deadline behavior
class TestTaskExtendBehavior(unittest.TestCase):
    """直接 import Task 模块跑业务逻辑，端到端验证四种拒绝路径。"""

    def setUp(self) -> None:
        from ai_intervention_agent.task_queue import Task

        self.Task = Task

    # Default keyword args for extend_deadline in tests
    EXT_KW = {"max_extends": 3, "min_seconds": 10, "max_seconds": 300}

    def test_extend_increases_timeout_and_used(self) -> None:
        t = self.Task(task_id="t1", prompt="hello", auto_resubmit_timeout=120)
        self.assertEqual(t.extends_used, 0)
        ok, err = t.extend_deadline(60, **self.EXT_KW)
        self.assertTrue(ok)
        self.assertIsNone(err)
        self.assertEqual(t.auto_resubmit_timeout, 180)
        self.assertEqual(t.extends_used, 1)

    def test_extend_respects_max_extends(self) -> None:
        t = self.Task(task_id="t1", prompt="hi", auto_resubmit_timeout=120)
        for _ in range(3):
            ok, _err = t.extend_deadline(60, **self.EXT_KW)
            self.assertTrue(ok)
        # 第 4 次应该被拒
        ok, err = t.extend_deadline(60, **self.EXT_KW)
        self.assertFalse(ok)
        self.assertEqual(err, "extends_limit_reached")
        self.assertEqual(t.extends_used, 3, "上限后 extends_used 不应再 +1")

    def test_extend_rejects_completed_task(self) -> None:
        from ai_intervention_agent.task_queue import TaskStatus

        t = self.Task(
            task_id="t1",
            prompt="hi",
            auto_resubmit_timeout=120,
            status=TaskStatus.COMPLETED,
        )
        ok, err = t.extend_deadline(60, **self.EXT_KW)
        self.assertFalse(ok)
        self.assertEqual(err, "task_completed")

    def test_extend_rejects_disabled_auto_resubmit(self) -> None:
        t = self.Task(task_id="t1", prompt="hi", auto_resubmit_timeout=0)
        ok, err = t.extend_deadline(60, **self.EXT_KW)
        self.assertFalse(ok)
        self.assertEqual(err, "auto_resubmit_disabled")

    def test_extend_rejects_seconds_out_of_range(self) -> None:
        t = self.Task(task_id="t1", prompt="hi", auto_resubmit_timeout=120)
        for bad in (5, 301, 0, -10):
            ok, err = t.extend_deadline(bad, **self.EXT_KW)
            self.assertFalse(ok, f"seconds={bad} 应被拒")
            self.assertEqual(err, "invalid_seconds")

    def test_extend_remaining_time_increases(self) -> None:
        """``get_remaining_time`` 应反映新的 auto_resubmit_timeout。"""
        t = self.Task(task_id="t1", prompt="hi", auto_resubmit_timeout=120)
        before = t.get_remaining_time()
        ok, _err = t.extend_deadline(60, **self.EXT_KW)
        self.assertTrue(ok)
        after = t.get_remaining_time()
        # 时间精度可能差 ±1s，所以用 >= before + 59 防止 race
        self.assertGreaterEqual(after, before + 59)

    def test_extend_keyword_only_enforced(self) -> None:
        """``extend_deadline`` limits must be keyword-only and required (runtime TypeError if omitted)."""
        from typing import Any, cast

        t = self.Task(task_id="t1", prompt="hi", auto_resubmit_timeout=120)
        with self.assertRaises(TypeError):
            cast(Any, t).extend_deadline(60)
        with self.assertRaises(TypeError):
            cast(Any, t).extend_deadline(60, max_extends=3, min_seconds=10)


# ============================================================
# B. Backend endpoint registration + constants
# ============================================================
class TestBackendEndpoint(unittest.TestCase):
    def setUp(self) -> None:
        self.src = TASK_ROUTE_PY.read_text(encoding="utf-8")

    def test_constants_defined(self) -> None:
        for const, expected in (
            ("COUNTDOWN_EXTENDS_MAX", 3),
            ("COUNTDOWN_EXTEND_DEFAULT_SECONDS", 60),
            ("COUNTDOWN_EXTEND_SECONDS_MIN", 10),
            ("COUNTDOWN_EXTEND_SECONDS_MAX", 300),
        ):
            self.assertRegex(
                self.src,
                rf"{const}:\s*int\s*=\s*{expected}",
                f"必须有模块常量 {const} = {expected}",
            )

    def test_extend_route_registered(self) -> None:
        self.assertIn(
            '@self.app.route("/api/tasks/<task_id>/extend", methods=["POST"])',
            self.src,
            "必须注册 POST /api/tasks/<task_id>/extend 路由",
        )

    def test_extend_route_has_rate_limit(self) -> None:
        """速率限制必须存在，防止恶意 spam。"""
        m = re.search(
            r'@self\.app\.route\("/api/tasks/<task_id>/extend".*?\n'
            r'\s*@self\.limiter\.limit\("([^"]+)"\)',
            self.src,
        )
        self.assertIsNotNone(
            m,
            "extend 路由必须紧跟 @self.limiter.limit(...) 速率限制装饰器",
        )
        assert m is not None
        # 必须是合理范围（不能 1000/min spammable，不能 1/hour 限制日常使用）
        self.assertRegex(
            m.group(1),
            r"\d+ per minute",
            "速率限制单位应是 per minute",
        )

    def test_extend_view_function_defined(self) -> None:
        self.assertIn(
            "def extend_task_deadline(task_id: str)",
            self.src,
            "必须有 extend_task_deadline 视图函数",
        )

    def test_extend_handles_404_for_unknown_task(self) -> None:
        m = re.search(
            r"def extend_task_deadline.*?(?=def \w|\Z)",
            self.src,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(m)
        assert m is not None
        body = m.group(0)
        # Route maps facade task_not_found to HTTP 404 (body may span lines)
        self.assertRegex(
            body,
            r'"task_not_found"[\s\S]*?404',
            "task 不存在时（facade 返回 task_not_found）必须返回 404",
        )

    def test_extend_handles_422_for_limit_reached(self) -> None:
        m = re.search(
            r"def extend_task_deadline.*?(?=def \w|\Z)",
            self.src,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(m)
        assert m is not None
        body = m.group(0)
        self.assertIn(
            "extends_limit_reached",
            body,
            "上限路径必须返回 extends_limit_reached error code",
        )
        self.assertIn(
            "422",
            body,
            "上限路径必须返回 422 状态码（区别于 400 的请求错误）",
        )

    def test_extend_rejects_bool_seconds(self) -> None:
        """bool 是 int 的子类，必须显式排除（防 ``True == 1`` 通过校验）。"""
        m = re.search(
            r"def extend_task_deadline.*?(?=def \w|\Z)",
            self.src,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(m)
        assert m is not None
        body = m.group(0)
        # 容忍 Black/ruff 格式化把 ``isinstance(requested_seconds, bool)``
        # 拆成 ``isinstance(\n   requested_seconds,\n   bool)`` 跨行的情况
        self.assertRegex(
            body,
            r"isinstance\(\s*requested_seconds\s*,\s*bool\s*\)",
            "必须显式 isinstance check bool（不能让 True 通过 int 校验）",
        )

    def test_list_tasks_exposes_extends_fields(self) -> None:
        """GET /api/tasks 必须返回 extends_used + extends_max，前端依赖。"""
        m = re.search(
            r'"task_id":\s*task\.task_id,(.*?)\}',
            self.src,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(m)
        assert m is not None
        body = m.group(1)
        self.assertIn(
            '"extends_used": task.extends_used',
            body,
            "GET /api/tasks 响应里必须有 extends_used 字段",
        )
        self.assertIn(
            '"extends_max": COUNTDOWN_EXTENDS_MAX',
            body,
            "GET /api/tasks 响应里必须有 extends_max 字段",
        )


# anchors in source
class TestDesignAnchors(unittest.TestCase):
    def test_task_queue_has_anchor(self) -> None:
        text = TASK_QUEUE_PY.read_text(encoding="utf-8")
        self.assertIn("def extend_task_deadline", text)
        self.assertIn("extends_used", text)

    def test_route_has_anchor(self) -> None:
        text = TASK_ROUTE_PY.read_text(encoding="utf-8")
        self.assertIn("/api/tasks/<task_id>/extend", text)
        self.assertIn("def extend_task_deadline", text)


if __name__ == "__main__":
    unittest.main()
