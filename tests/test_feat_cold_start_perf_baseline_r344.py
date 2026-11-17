"""Cold start 路径耗时上限。

锁定首次 import 与实例化：``WebFeedbackUI``、``server.mcp``、
``ConfigManager``、``NotificationManager``、``TaskQueue``。

三层：可导入；单步在 budget 内；完整冷启动序列在总 budget 内（CI 容差更宽）。
"""

from __future__ import annotations

import os
import sys
import time
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent

PERF_BUDGETS = {
    "import_web_ui": 1000,
    "import_server": 2500,
    "config_manager_get": 1000,
    "notification_manager_init": 500,
    "task_queue_init": 500,
    "total_cold_start": 5000,
}

GITHUB_COVERAGE_PERF_BUDGETS = {
    "total_cold_start": 6000,
}


def _is_github_coverage_gate() -> bool:
    return (
        os.environ.get("GITHUB_ACTIONS") == "true"
        and os.environ.get("AIIA_CI_GATE_WITH_COVERAGE") == "1"
    )


def _perf_budget_ms(name: str) -> int:
    if _is_github_coverage_gate():
        return GITHUB_COVERAGE_PERF_BUDGETS.get(name, PERF_BUDGETS[name])
    return PERF_BUDGETS[name]


def _reset_singletons():
    """测试前重置单例，避免计时不准。"""
    try:
        from ai_intervention_agent.notification_manager import (
            NotificationManager,
        )

        nm = NotificationManager()
        if hasattr(nm, "reset_for_testing"):
            nm.reset_for_testing()
    except Exception:  # broad: defensive cleanup
        pass


@pytest.fixture(autouse=True)
def _ensure_clean_state():
    _reset_singletons()
    yield
    _reset_singletons()


class TestLayer1ColdStartAnchor:
    """Layer 1: 目标模块可导入，目标类可实例化。"""

    def test_web_ui_importable(self):
        from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: F401

    def test_server_importable(self):
        from ai_intervention_agent.server import mcp  # noqa: F401

    def test_config_manager_importable(self):
        from ai_intervention_agent.config_manager import (
            get_config,
        )

        cfg = get_config()
        assert cfg is not None

    def test_notification_manager_instantiable(self):
        from ai_intervention_agent.notification_manager import (
            NotificationManager,
        )

        nm = NotificationManager()
        assert nm is not None

    def test_task_queue_instantiable(self):
        from ai_intervention_agent.task_queue import TaskQueue

        q = TaskQueue()
        assert q is not None


class TestLayer2PerOperationBudget:
    """Layer 2: 每个操作在 budget 内完成 (cold start path)。

    注意：由于 Python module cache，单次 pytest run 内多次 import 同一模
    块只有第一次是 "cold". 后续都会从 sys.modules 返回 cached 引用。我们
    用 import 后立即 del + re-import 模拟 cold，但只对 ConfigManager /
    NotificationManager / TaskQueue 的实例化时间做严格 budget 检
    查（import 时间无法真正 reset）。
    """

    def test_config_manager_get_within_budget(self):
        from ai_intervention_agent.config_manager import get_config

        t0 = time.perf_counter()
        get_config()
        elapsed_ms = (time.perf_counter() - t0) * 1000
        assert elapsed_ms < PERF_BUDGETS["config_manager_get"], (
            f"ConfigManager.get_config() took {elapsed_ms:.2f}ms, "
            f"exceeds budget {PERF_BUDGETS['config_manager_get']}ms. "
            f"Investigate eager I/O or heavy imports."
        )

    def test_notification_manager_init_within_budget(self):
        from ai_intervention_agent.notification_manager import (
            NotificationManager,
        )

        t0 = time.perf_counter()
        NotificationManager()
        elapsed_ms = (time.perf_counter() - t0) * 1000
        assert elapsed_ms < PERF_BUDGETS["notification_manager_init"], (
            f"NotificationManager() took {elapsed_ms:.2f}ms, "
            f"exceeds budget "
            f"{PERF_BUDGETS['notification_manager_init']}ms."
        )

    def test_task_queue_init_within_budget(self):
        from ai_intervention_agent.task_queue import TaskQueue

        t0 = time.perf_counter()
        TaskQueue()
        elapsed_ms = (time.perf_counter() - t0) * 1000
        assert elapsed_ms < PERF_BUDGETS["task_queue_init"], (
            f"TaskQueue() took {elapsed_ms:.2f}ms, "
            f"exceeds budget {PERF_BUDGETS['task_queue_init']}ms."
        )


class TestLayer3TotalColdStartBudget:
    """Layer 3: 完整 cold start 序列 < total budget。

    模拟真实 cold start: 用 subprocess 启动新 Python interpreter，完成
    full import + instance init，测量总耗时 (类似 ``mcp serve`` 真实启动
    场景)。
    """

    def test_full_cold_start_within_total_budget(self):
        import subprocess

        script = """
import time
t0 = time.perf_counter()
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.server import mcp
from ai_intervention_agent.config_manager import get_config
from ai_intervention_agent.notification_manager import NotificationManager
from ai_intervention_agent.task_queue import TaskQueue
get_config()
NotificationManager()
TaskQueue()
print(f'{(time.perf_counter() - t0) * 1000:.2f}')
"""
        budget_ms = _perf_budget_ms("total_cold_start")
        result = subprocess.run(
            [sys.executable, "-c", script],
            capture_output=True,
            text=True,
            timeout=budget_ms / 1000 + 5,
            cwd=str(REPO_ROOT),
        )
        assert result.returncode == 0, (
            f"cold start subprocess failed: {result.stderr!r}"
        )
        elapsed_ms = float(result.stdout.strip())
        assert elapsed_ms < budget_ms, (
            f"full cold start took {elapsed_ms:.2f}ms, exceeds "
            f"budget {budget_ms}ms. Investigate "
            f"heavy imports or eager initialization."
        )
