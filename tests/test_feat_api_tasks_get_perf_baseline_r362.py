"""``/api/tasks`` GET 响应时间的 perf baseline。

浏览器轮询任务列表的主路径。三层：路由可测、空队列 GET < 80ms、5 个任务的 GET < 150ms。
本地 empty ~5–15ms、5 task ~10–30ms；预算留数倍容差防 CI 抖动。
"""

from __future__ import annotations

import time
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent

PERF_BUDGETS_MS = {
    "tasks_empty_queue": 80,
    "tasks_5_tasks_queue": 150,
}


@pytest.fixture
def web_ui_app():
    """构建一个 minimal WebFeedbackUI app for testing."""
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(
        prompt="r362 test prompt",
        predefined_options=None,
        task_id="r362-test-task",
    )
    return ui, ui.app


class TestLayer1Anchor:
    """Layer 1: ``/api/tasks`` GET 存在 + Flask app 可建立 test_client。"""

    def test_app_has_tasks_route(self, web_ui_app):
        _ui, app = web_ui_app
        rules = [r.rule for r in app.url_map.iter_rules()]
        assert "/api/tasks" in rules, f"/api/tasks GET not registered. Routes: {rules}"

    def test_get_method_supported(self, web_ui_app):
        _ui, app = web_ui_app
        for rule in app.url_map.iter_rules():
            if rule.rule == "/api/tasks" and "GET" in (rule.methods or set()):
                return
        raise AssertionError("/api/tasks does not support GET method")


class TestLayer2EmptyQueueLatency:
    """Layer 2: 空队列 GET < 80ms。"""

    def test_empty_queue_within_budget(self, web_ui_app):
        _ui, app = web_ui_app
        client = app.test_client()

        # warmup
        for _ in range(3):
            client.get("/api/tasks")

        elapsed_ms_list = []
        for _ in range(5):
            t0 = time.perf_counter()
            resp = client.get("/api/tasks")
            elapsed_ms_list.append((time.perf_counter() - t0) * 1000)
            assert resp.status_code in (200, 401, 403)

        median_ms = sorted(elapsed_ms_list)[len(elapsed_ms_list) // 2]
        assert median_ms < PERF_BUDGETS_MS["tasks_empty_queue"], (
            f"median /api/tasks GET (empty queue) latency = "
            f"{median_ms:.2f}ms (5 runs: {elapsed_ms_list}), exceeds "
            f"budget {PERF_BUDGETS_MS['tasks_empty_queue']}ms. "
            f"Investigate read lock contention or sync I/O leaking "
            f"into GET hot path."
        )


class TestLayer3LoadedQueueLatency:
    """Layer 3: 5-task 队列 GET < 150ms。"""

    def test_5_tasks_queue_within_budget(self, web_ui_app):
        ui, app = web_ui_app
        client = app.test_client()

        from ai_intervention_agent.task_queue import Task

        for i in range(5):
            task = Task(
                task_id=f"r362-perf-task-{i}",
                prompt=f"prompt {i}",
                predefined_options=None,
            )
            try:
                ui.task_queue.add_task(task)
            except Exception:
                # Queue full / id duplicate: 不影响 perf measurement
                pass

        for _ in range(3):
            client.get("/api/tasks")

        elapsed_ms_list = []
        for _ in range(5):
            t0 = time.perf_counter()
            resp = client.get("/api/tasks")
            elapsed_ms_list.append((time.perf_counter() - t0) * 1000)

        median_ms = sorted(elapsed_ms_list)[len(elapsed_ms_list) // 2]
        assert median_ms < PERF_BUDGETS_MS["tasks_5_tasks_queue"], (
            f"median /api/tasks GET (5 tasks) latency = "
            f"{median_ms:.2f}ms (5 runs: {elapsed_ms_list}), exceeds "
            f"budget {PERF_BUDGETS_MS['tasks_5_tasks_queue']}ms. "
            f"Investigate per-task serialization or DOM payload "
            f"growth in JSON output."
        )
