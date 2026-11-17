"""SSE schema 校验：sticky env、HTTP sse-stats JSON、文档关键词与源码一致、counter 为 int。

补 ``test_sse_schema_validate_toggle_r205.py`` 未覆盖的 post-init 不变量、
``/api/system/sse-stats`` 字段，以及 configuration 文档中的设计词在 task 源码出现。
"""

from __future__ import annotations

import json
import os
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from flask import Flask

from ai_intervention_agent.web_ui_routes import task as task_module
from ai_intervention_agent.web_ui_routes.task import (
    _SSE_SCHEMA_VALIDATE_ENV_VAR,
    _SSEBus,
)

# EnhancedLogger 包装了 logging.Logger；拿底层 logger.name 给 assertLogs 用。
_TASK_LOGGER_NAME: str = task_module.logger.logger.name


def _clear_log_dedup_cache() -> None:
    """清空 EnhancedLogger 去重缓存，便于 assertLogs。"""
    task_module.logger.deduplicator.cache.clear()


def _make_bus_with_env(env_value: str | None) -> _SSEBus:
    """按 env 新建 ``_SSEBus``（mode 在构造时固定）。"""
    env: dict[str, str] = {}
    if env_value is not None:
        env[_SSE_SCHEMA_VALIDATE_ENV_VAR] = env_value
    with patch.dict("os.environ", env, clear=False):
        if env_value is None and _SSE_SCHEMA_VALIDATE_ENV_VAR in os.environ:
            os.environ.pop(_SSE_SCHEMA_VALIDATE_ENV_VAR, None)
        return _SSEBus()


# Sticky read invariant


class TestStickyReadInvariant(unittest.TestCase):
    """bus 创建后改 env 不得改变 schema 校验 mode、日志级别与计数。"""

    def setUp(self) -> None:
        _clear_log_dedup_cache()

    def test_mode_attribute_does_not_change_after_env_change(self) -> None:
        """env var 在 bus 创建后被改 → bus._schema_validate_mode 不变。"""
        bus = _make_bus_with_env("warn")
        self.assertEqual(bus._schema_validate_mode, "warn")
        # post-init 改 env var → mode attribute 不变
        with patch.dict(
            "os.environ", {_SSE_SCHEMA_VALIDATE_ENV_VAR: "strict"}, clear=False
        ):
            self.assertEqual(
                bus._schema_validate_mode,
                "warn",
                "docs 承诺 Twelve-Factor sticky: post-init env var "
                "改动不应改 bus._schema_validate_mode",
            )

    def test_emit_log_level_does_not_change_after_env_change(self) -> None:
        """env var post-init 改成 strict → 违规日志仍走 warn 的 ``WARNING`` level。"""
        bus = _make_bus_with_env("warn")
        with patch.dict(
            "os.environ", {_SSE_SCHEMA_VALIDATE_ENV_VAR: "strict"}, clear=False
        ):
            # 触发 violation，仍走 logger.warning (warn mode) 而非
            # logger.error (strict mode)；sticky 契约。
            with self.assertLogs(_TASK_LOGGER_NAME, level="WARNING") as cm:
                bus.emit("task_changed", {"task_id": "t1"})  # 缺 required
            warn_logs = [
                r for r in cm.records if "SSE schema warn violation" in r.getMessage()
            ]
            self.assertGreaterEqual(
                len(warn_logs),
                1,
                "sticky 契约：warn-init bus 即使 env var 改成 strict, log "
                "仍走 warning 级的 schema 违规文案 (不是 strict 的 error)",
            )

    def test_counter_increments_consistently_across_env_change(self) -> None:
        """env var post-init 改了，counter 仍按 warn 模式 +1（每次 emit）。"""
        bus = _make_bus_with_env("warn")
        with self.assertLogs(_TASK_LOGGER_NAME, level="WARNING"):
            bus.emit("task_changed", {"task_id": "t1"})  # invalid
        self.assertEqual(bus._schema_violation_total, 1)
        # 改 env var 到 off 后，再 emit invalid 仍 counter += 1 (sticky)
        with patch.dict(
            "os.environ", {_SSE_SCHEMA_VALIDATE_ENV_VAR: "off"}, clear=False
        ):
            _clear_log_dedup_cache()
            with self.assertLogs(_TASK_LOGGER_NAME, level="WARNING"):
                bus.emit("task_changed", {"task_id": "t2"})  # invalid
            self.assertEqual(
                bus._schema_violation_total,
                2,
                "sticky 契约：warn-init bus 不会因为 env var 改成 off 就停止计数",
            )


# ---------------------------------------------------------------------------
# 2. HTTP /api/system/sse-stats endpoint JSON round-trip
# ---------------------------------------------------------------------------


class TestStatsEndpointJsonRoundTrip(unittest.TestCase):
    """``GET /api/system/sse-stats`` JSON 须含 ``schema_validate_mode`` 与 ``schema_violation_total``。"""

    def _make_app_and_bus_with_mode(self, mode: str) -> tuple[Flask, _SSEBus]:
        """构造一个测试用 Flask app + 替换 module-level ``_sse_bus`` 实例。

        sse_stats() endpoint 是 lazy import + 直接读 module-level
        ``_sse_bus`` (``from ai_intervention_agent.web_ui_routes.task
        import _sse_bus``)，要让 HTTP test 看到 mode != "off" 的 bus,
        必须在调 endpoint 之前 monkey-patch 整个 ``task._sse_bus``。
        """
        new_bus = _make_bus_with_env(mode)
        task_module._sse_bus = new_bus  # type: ignore[assignment]
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="r212-test", host="127.0.0.1", port=0)
        return ui.app, new_bus

    def test_endpoint_returns_schema_validate_mode_field(self) -> None:
        app, _bus = self._make_app_and_bus_with_mode("warn")
        client = app.test_client()
        resp = client.get("/api/system/sse-stats")
        self.assertEqual(resp.status_code, 200)
        body = json.loads(resp.get_data(as_text=True))
        self.assertIn(
            "schema_validate_mode",
            body,
            "/api/system/sse-stats 必须暴露 schema_validate_mode 字段",
        )
        self.assertEqual(body["schema_validate_mode"], "warn")

    def test_endpoint_returns_schema_violation_total_field(self) -> None:
        app, _bus = self._make_app_and_bus_with_mode("warn")
        client = app.test_client()
        resp = client.get("/api/system/sse-stats")
        self.assertEqual(resp.status_code, 200)
        body = json.loads(resp.get_data(as_text=True))
        self.assertIn(
            "schema_violation_total",
            body,
            "/api/system/sse-stats 必须暴露 schema_violation_total 字段",
        )
        self.assertEqual(body["schema_violation_total"], 0)
        self.assertIsInstance(body["schema_violation_total"], int)

    def test_endpoint_reflects_post_emit_counter_change(self) -> None:
        """触发 violation 后，再次 GET endpoint 必须返回更新后的计数。"""
        app, bus = self._make_app_and_bus_with_mode("warn")
        client = app.test_client()
        # 触发 2 次 violation
        with self.assertLogs(_TASK_LOGGER_NAME, level="WARNING"):
            bus.emit("task_changed", {"task_id": "t1"})
            _clear_log_dedup_cache()
            bus.emit("task_changed", {"task_id": "t2"})
        resp = client.get("/api/system/sse-stats")
        body = json.loads(resp.get_data(as_text=True))
        self.assertEqual(
            body["schema_violation_total"],
            2,
            "endpoint 必须返回最新 counter, 不是 cache 的旧值",
        )


# Docs keyword drift


class TestR210DocsKeywordInR205Code(unittest.TestCase):
    """configuration 文档中的 Twelve-Factor / fire-and-forget 等词须在 task 源码注释出现。"""

    @classmethod
    def setUpClass(cls) -> None:
        task_py = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "task.py"
        )
        system_py = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "system.py"
        )
        cls.task_text = task_py.read_text(encoding="utf-8")
        cls.system_text = system_py.read_text(encoding="utf-8")

    def test_twelve_factor_keyword_in_r205_source(self) -> None:
        """task.py 注释须含 Twelve-Factor sticky 相关表述。"""
        # grep task.py 注释
        self.assertIn(
            "Twelve-Factor",
            self.task_text,
            "docs 提到 'Twelve-Factor sticky'，task.py 注释须含同款表述"
            "以便源码 grep 能定位设计说明",
        )

    def test_fire_and_forget_keyword_in_r205_source(self) -> None:
        """task.py 注释须含 fire-and-forget 或同义表述。"""
        candidates = ["fire-and-forget", "fire and forget"]
        found = any(c in self.task_text for c in candidates)
        self.assertTrue(
            found,
            "docs 提到 fire-and-forget 契约，task.py 注释须含同款表述 "
            f"(任一: {candidates}) 以便源码 grep 能定位",
        )


# ---------------------------------------------------------------------------
# 4. Counter type stability invariant
# ---------------------------------------------------------------------------


class TestCounterTypeStability(unittest.TestCase):
    """``_schema_violation_total`` 与 stats 快照中的计数须为 ``int``（非 bool）。"""

    def setUp(self) -> None:
        # 先清空 dedup cache
        _clear_log_dedup_cache()

    def test_instance_attribute_type_is_int(self) -> None:
        bus = _make_bus_with_env("warn")
        self.assertIsInstance(
            bus._schema_violation_total,
            int,
            "_schema_violation_total 必须是 int (不是 float / Counter / etc)",
        )
        # 排除 bool（int 子类）
        self.assertNotIsInstance(
            bus._schema_violation_total,
            bool,
            "_schema_violation_total 不应该是 bool (即使 bool 是 int 子类)",
        )

    def test_stats_snapshot_field_type_is_int(self) -> None:
        bus = _make_bus_with_env("warn")
        with self.assertLogs(_TASK_LOGGER_NAME, level="WARNING"):
            bus.emit("task_changed", {"task_id": "t1"})  # invalid -> counter += 1
        snap = bus.stats_snapshot()
        self.assertIsInstance(
            snap["schema_violation_total"],
            int,
            "stats_snapshot()['schema_violation_total'] 必须是 int",
        )
        self.assertNotIsInstance(snap["schema_violation_total"], bool)


if __name__ == "__main__":
    unittest.main()
