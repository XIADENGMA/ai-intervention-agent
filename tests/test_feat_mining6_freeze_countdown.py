"""mining-6 Track A — freeze countdown button (cycle-5 §3.6 derivative).

【背景】cycle-5 §3.6 close ``auto_resubmit: once`` as not-borrow，但
derivative idea 是：让用户在 web UI 单击 freeze 一个 task 的倒计时。
比 server-side once enforcement 干净 —— task 已支持 ``auto_resubmit_timeout
<= 0`` = 禁用语义，freeze 操作只是新增 endpoint + UI button。R699 起两端的
按钮在界面上隐藏；R978（用户决定 2）把按钮的标记、样式、脚本和文案一并删除，
``POST /api/tasks/<id>/freeze`` 留给 API 调用方。

【测试覆盖】
  - ``Task.freeze_deadline`` 单元行为 + 边界（completed / already-frozen）
  - ``TaskQueue.freeze_task_deadline`` facade（write lock + error code）
  - ``POST /api/tasks/<id>/freeze`` 路由（happy path / 404 / 400 / 409）
  - 页面倒计时归零时用户仍在输入就不提交（R699）
  - watchdog label set 包含 ``freeze_task_deadline``
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
JS_PATH = SRC / "static" / "js" / "multi_task.js"
ROUTE_PY_PATH = SRC / "web_ui_routes" / "task.py"


class TestTaskFreezeDeadlineUnit(unittest.TestCase):
    """Direct ``Task.freeze_deadline`` invocation — 独立于 TaskQueue."""

    def _make_task(self, timeout: int = 60, status: str = "active"):
        from ai_intervention_agent.task_queue import Task

        return Task(
            task_id="t-freeze-unit",
            prompt="freeze test",
            auto_resubmit_timeout=timeout,
            status=status,
        )

    def test_freeze_active_task_sets_timeout_to_zero(self) -> None:
        t = self._make_task(timeout=120)
        success, error_code = t.freeze_deadline()
        self.assertTrue(success)
        self.assertIsNone(error_code)
        self.assertEqual(t.auto_resubmit_timeout, 0)

    def test_freeze_already_frozen_returns_error(self) -> None:
        t = self._make_task(timeout=0)
        success, error_code = t.freeze_deadline()
        self.assertFalse(success)
        self.assertEqual(error_code, "already_frozen")

    def test_freeze_completed_task_returns_error(self) -> None:
        t = self._make_task(timeout=60, status="completed")
        success, error_code = t.freeze_deadline()
        self.assertFalse(success)
        self.assertEqual(error_code, "task_completed")

    def test_freeze_makes_is_expired_false(self) -> None:
        """frozen task 不应 expire（auto_resubmit_timeout <= 0 已禁用）."""
        t = self._make_task(timeout=60)
        t.freeze_deadline()
        self.assertFalse(t.is_expired())

    def test_freeze_makes_remaining_time_zero(self) -> None:
        t = self._make_task(timeout=60)
        t.freeze_deadline()
        self.assertEqual(t.get_remaining_time(), 0)


class TestTaskQueueFreezeFacade(unittest.TestCase):
    def _make_queue(self):
        from ai_intervention_agent.task_queue import Task, TaskQueue

        tq = TaskQueue()
        task = Task(
            task_id="t-freeze-facade",
            prompt="facade test",
            auto_resubmit_timeout=120,
        )
        tq._tasks[task.task_id] = task
        return tq, task

    def test_facade_freeze_returns_success_tuple(self) -> None:
        tq, task = self._make_queue()
        success, error_code, timeout_after = tq.freeze_task_deadline(task.task_id)
        self.assertTrue(success)
        self.assertIsNone(error_code)
        self.assertEqual(timeout_after, 0)
        self.assertEqual(task.auto_resubmit_timeout, 0)

    def test_facade_freeze_missing_task(self) -> None:
        tq, _ = self._make_queue()
        success, error_code, timeout_after = tq.freeze_task_deadline("does-not-exist")
        self.assertFalse(success)
        self.assertEqual(error_code, "task_not_found")
        self.assertEqual(timeout_after, 0)

    def test_facade_freeze_already_frozen(self) -> None:
        tq, task = self._make_queue()
        tq.freeze_task_deadline(task.task_id)
        success, error_code, _ = tq.freeze_task_deadline(task.task_id)
        self.assertFalse(success)
        self.assertEqual(error_code, "already_frozen")


class TestRouteContent(unittest.TestCase):
    """Text-level checks on the route source to avoid TaskQueue-singleton
    shared-state pollution (lesson from cr40 health-fix sweep #2)."""

    def setUp(self) -> None:
        self.src = ROUTE_PY_PATH.read_text(encoding="utf-8")

    def test_route_decorated_with_freeze_path(self) -> None:
        self.assertIn('"/api/tasks/<task_id>/freeze", methods=["POST"]', self.src)

    def test_route_calls_freeze_task_deadline_facade(self) -> None:
        self.assertIn("task_queue.freeze_task_deadline(", self.src)

    def test_route_handles_task_not_found_404(self) -> None:
        self.assertIn('"task_not_found"', self.src)
        self.assertIn(", 404", self.src)

    def test_route_handles_already_frozen_409(self) -> None:
        self.assertIn('"already_frozen"', self.src)
        self.assertIn("409", self.src)

    def test_route_returns_new_timeout_field(self) -> None:
        self.assertIn('"new_auto_resubmit_timeout"', self.src)

    def test_route_has_rate_limit(self) -> None:
        self.assertIn('@self.limiter.limit("10 per minute")', self.src)


class TestTickGuardR699(unittest.TestCase):
    def test_tick_zero_guard_keeps_task_alive_while_typing_r699(self) -> None:
        """R699：倒计时归零但用户仍在输入时，tick 不得触发自动提交。

        typing-hold（R689）在剩余 ≤ 15 s 时自动延长；归零时延长请求还在路上、
        或这次请求失败了（离线、5xx）时本守卫兜底——保持 timer 存活并跳过提交，
        直到用户停止输入。R883：服务器明确拒绝（``extends_limit_reached``，
        输入延长已达上限）之后不再保持，转而提交已输入的内容，否则页面是在等
        backend 把任务关掉。
        """
        js = JS_PATH.read_text(encoding="utf-8")
        # 定位改用代码特征（旧实现以注释行为锚，注释已清理）：
        # tick 归零分支 `if (entry.remaining <= 0) {` 后 800 字符内必须有守卫
        idx = js.find("if (entry.remaining <= 0) {")
        self.assertGreater(idx, 0)
        snippet = js[idx : idx + 800]
        self.assertIn(
            "taskId === activeTaskId && isUserActivelyTyping()",
            snippet,
            "tick 归零分支必须带「输入中不提交」守卫（R699）",
        )


class TestWatchdogLabel(unittest.TestCase):
    """新增的 ``freeze_task_deadline`` 必须出现在 watchdog label 期望集中
    （cr40 health-fix #3 lesson — extend_task_deadline 当年漏加导致破测）."""

    def test_label_in_expected_set(self) -> None:
        watchdog_test = REPO_ROOT / "tests" / "test_lock_watchdog_full_coverage_r52a.py"
        src = watchdog_test.read_text(encoding="utf-8")
        self.assertIn('"freeze_task_deadline": "freeze_task_deadline"', src)


if __name__ == "__main__":
    unittest.main()
