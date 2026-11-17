"""``GET /api/system/health`` 扩展字段与 notification 降级规则。

在 ``test_system_health_r53f.py`` 路由/rate-limit/状态枚举基础上，增补
``notification`` 子检查、``version`` / ``uptime_seconds`` / ``config_file_path``；
notification 在 enabled、样本≥30、成功率<0.8 时参与 degraded。handler 不得直接
``get_config()``；字段经 ``_safe_*`` helpers 读取，异常不得导致 5xx。
"""

from __future__ import annotations

import re
import sys
import time
import unittest
from pathlib import Path
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.web_ui_routes import system as system_module

SOURCE = Path(system_module.__file__).read_text(encoding="utf-8")


def _system_health_body() -> str:
    """提取 ``system_health()`` handler 的源码片段，用于做静态契约断言。"""
    m = re.search(
        r"def system_health\(\).*?(?=\n        @self\.app\.route|\nclass )",
        SOURCE,
        re.DOTALL,
    )
    if not m:
        raise AssertionError("无法在 system.py 里定位 system_health() handler 体")
    return m.group(0)


# ---------------------------------------------------------------------------
# 1. 新增子检查 + 顶层字段（静态源码契约）
# ---------------------------------------------------------------------------


class TestNotificationCheckPresent(unittest.TestCase):
    """handler 必须聚合 ``notification`` 检查。"""

    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_aggregates_notification_check(self) -> None:
        self.assertIn(
            '"notification"',
            self.body,
            "/api/system/health 必须聚合 notification 子检查",
        )

    def test_uses_safe_notification_summary_helper(self) -> None:
        self.assertIn(
            "_safe_notification_summary(now)",
            self.body,
            "notification 检查必须走 _safe_notification_summary(now) helper"
            "（避免直接读敏感 config，并复用请求时间快照）",
        )
        self.assertNotIn(
            "_safe_notification_summary()",
            self.body,
            "system_health handler 不应无参调用 summary，否则会重新读一次 wall-clock",
        )

    def test_reuses_request_timestamp_snapshot_for_notification_summary(self) -> None:
        self.assertIn(
            "now = time.time()",
            self.body,
            "health handler 必须先捕获请求级 wall-clock 快照",
        )
        self.assertIn(
            "ts = int(now)",
            self.body,
            "ts_unix 必须来自同一个请求级 wall-clock 快照",
        )
        self.assertIn(
            "_safe_notification_summary(now)",
            self.body,
            "notification provider age 计算必须复用 health 请求时间快照",
        )

    def test_status_decision_avoids_eager_empty_dict_fallbacks(self) -> None:
        self.assertIn('checks.get("sse_bus")', self.body)
        self.assertIn('checks.get("recent_errors")', self.body)
        self.assertIn('checks.get("notification")', self.body)
        self.assertNotIn('checks.get("sse_bus", {})', self.body)
        self.assertNotIn('checks.get("recent_errors", {})', self.body)
        self.assertNotIn('checks.get("notification", {})', self.body)


class TestTopLevelMetadataFieldsPresent(unittest.TestCase):
    """payload 必须含顶层 ``version`` / ``uptime_seconds`` / ``config_file_path``。"""

    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_version_field_present(self) -> None:
        self.assertIn(
            '"version"',
            self.body,
            "payload 必须含 version 字段",
        )

    def test_uptime_seconds_field_present(self) -> None:
        self.assertIn(
            '"uptime_seconds"',
            self.body,
            "payload 必须含 uptime_seconds 字段",
        )

    def test_config_file_path_field_present(self) -> None:
        self.assertIn(
            '"config_file_path"',
            self.body,
            "payload 必须含 config_file_path 字段",
        )


# 2. 保留既有 handler 契约（不直接 get_config）


class TestEarlierContractsStillHold(unittest.TestCase):
    """增强不得破坏 handler 不调用 ``get_config()`` 等既有约束。"""

    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_no_get_config_in_handler_body(self) -> None:
        """handler 源码中不得出现 ``get_config()``。"""
        self.assertNotIn(
            "get_config()",
            self.body,
            "handler 不应直接读 config（config 字段值改用 "
            "_safe_config_file_path() helper 间接读路径）",
        )

    def test_no_task_prompt_in_handler_body(self) -> None:
        self.assertNotIn(
            "task.prompt",
            self.body,
            "handler 不应触碰 task.prompt",
        )

    def test_three_status_values_still_present(self) -> None:
        for value in ("healthy", "degraded", "unhealthy"):
            with self.subTest(value=value):
                self.assertIn(
                    f'"{value}"',
                    self.body,
                    f"不应破坏 status enum：{value!r} 必须保留",
                )

    def test_503_still_associated_with_unhealthy(self) -> None:
        m = re.search(r'503\s+if\s+status\s*==\s*"unhealthy"', self.body)
        self.assertIsNotNone(
            m,
            "不应破坏既有决策：503 仍必须只对应 unhealthy",
        )


# ---------------------------------------------------------------------------
# 3. helpers 行为契约（静态源码 + 运行时）
# ---------------------------------------------------------------------------


class TestHelpersDefinedAtModuleLevel(unittest.TestCase):
    """``_safe_*`` helpers 须在模块级定义。"""

    def test_safe_uptime_seconds_defined(self) -> None:
        self.assertTrue(
            hasattr(system_module, "_safe_uptime_seconds"),
            "_safe_uptime_seconds 必须在 module 级别可调用",
        )

    def test_safe_project_version_defined(self) -> None:
        self.assertTrue(
            hasattr(system_module, "_safe_project_version"),
            "_safe_project_version 必须在 module 级别可调用",
        )

    def test_safe_config_file_path_defined(self) -> None:
        self.assertTrue(
            hasattr(system_module, "_safe_config_file_path"),
            "_safe_config_file_path 必须在 module 级别可调用",
        )

    def test_safe_notification_summary_defined(self) -> None:
        self.assertTrue(
            hasattr(system_module, "_safe_notification_summary"),
            "_safe_notification_summary 必须在 module 级别可调用",
        )


class TestSafeUptimeSeconds(unittest.TestCase):
    """``_safe_uptime_seconds`` 行为契约。"""

    def test_returns_float_when_healthy(self) -> None:
        from ai_intervention_agent import process_meta

        # 起点定在 30 秒前：这个文件单独跑时，``process_meta`` 要到这一行才第一次被导入，
        # 起点就是此刻，不固定起点的话 uptime 会四舍五入成 0.0。
        with patch.object(process_meta, "PROCESS_STARTED_AT_UNIX", time.time() - 30.0):
            result = system_module._safe_uptime_seconds()
        self.assertIsNotNone(result, "正常情况下应返回 float（进程已启动）")
        # 让 ty narrow result 为 float（``assertIsNotNone`` 不更新 ty 的
        # 类型推断，下方 ``assertGreaterEqual`` 会因 ``Optional[float]`` 与
        # ``float`` 的 overload 不匹配报 no-matching-overload）。
        assert result is not None
        self.assertIsInstance(result, float)
        self.assertGreaterEqual(result, 30.0, "uptime 要从起点算起，至少 30 秒")
        self.assertLess(result, 90.0, "uptime 不应比起点后的时间多出一大截")

    def test_returns_none_on_missing_attribute(self) -> None:
        """``process_meta`` 的 ``PROCESS_STARTED_AT_UNIX`` 缺失时 graceful 返回 None。"""
        from ai_intervention_agent import process_meta

        original = process_meta.PROCESS_STARTED_AT_UNIX
        try:
            del process_meta.PROCESS_STARTED_AT_UNIX
            result = system_module._safe_uptime_seconds()
            self.assertIsNone(result, "属性缺失时必须返回 None，而不是抛")
        finally:
            process_meta.PROCESS_STARTED_AT_UNIX = original

    def test_returns_none_on_invalid_type(self) -> None:
        from ai_intervention_agent import process_meta

        original = process_meta.PROCESS_STARTED_AT_UNIX
        try:
            # 故意赋 str 测 graceful 降级。原版用的 mypy ``type ignore``
            # 注释 ty 不认（ty 仍报 invalid-assignment），改 ty 原生
            # 语法。
            process_meta.PROCESS_STARTED_AT_UNIX = "not a number"  # ty: ignore[invalid-assignment]
            result = system_module._safe_uptime_seconds()
            self.assertIsNone(result, "类型不对时必须返回 None")
        finally:
            process_meta.PROCESS_STARTED_AT_UNIX = original


class TestSafeProjectVersion(unittest.TestCase):
    """``_safe_project_version`` 行为契约。"""

    def test_returns_string_when_healthy(self) -> None:
        result = system_module._safe_project_version()
        self.assertIsNotNone(result, "正常情况下应返回字符串版本号")
        self.assertIsInstance(result, str)

    def test_returns_none_on_exception(self) -> None:
        with patch(
            "ai_intervention_agent.web_ui.get_project_version",
            side_effect=RuntimeError("simulated"),
        ):
            result = system_module._safe_project_version()
            self.assertIsNone(result, "get_project_version 抛异常时必须返回 None")


class TestSafeConfigFilePath(unittest.TestCase):
    """``_safe_config_file_path`` 行为契约。"""

    def test_returns_string_or_none(self) -> None:
        result = system_module._safe_config_file_path()
        # 可能是 str（配置文件已加载）或 None（exception path），都不能抛
        self.assertTrue(
            result is None or isinstance(result, str),
            "返回值必须是 str 或 None",
        )

    def test_returns_none_on_get_config_exception(self) -> None:
        """``get_config()`` 抛异常时 helper 必须 graceful 返回 None。"""
        with patch(
            "ai_intervention_agent.web_ui_routes.system.get_config",
            side_effect=RuntimeError("simulated config load failure"),
        ):
            result = system_module._safe_config_file_path()
            self.assertIsNone(result, "get_config 异常时必须 graceful 返回 None")


class TestSafeNotificationSummary(unittest.TestCase):
    """``_safe_notification_summary`` 行为契约。"""

    def test_returns_dict_or_none(self) -> None:
        result = system_module._safe_notification_summary()
        self.assertTrue(
            result is None or isinstance(result, dict),
            "返回值必须是 dict 或 None",
        )

    def test_dict_shape_matches_contract(self) -> None:
        result = system_module._safe_notification_summary()
        if result is None:
            self.skipTest("notification_manager 不可用，跳过 shape 检查")
        # ``per_provider`` 摘要不含 ``last_error`` 原文，仅 ``last_error_present``
        expected_keys = {
            "enabled",
            "providers_count",
            "queue_size",
            "delivery_success_rate",
            "events_finalized",
            "events_in_flight",
            "per_provider",
        }
        actual_keys = set(result.keys())
        self.assertEqual(
            expected_keys,
            actual_keys,
            f"summary keys 不匹配契约：缺 {expected_keys - actual_keys}，"
            f"多 {actual_keys - expected_keys}",
        )

    def test_no_sensitive_fields_in_summary(self) -> None:
        """summary 不能含 ``config`` 子树（含 token / bark_secret 等）。"""
        result = system_module._safe_notification_summary()
        if result is None:
            self.skipTest("notification_manager 不可用，跳过敏感字段检查")
        forbidden = {"config", "providers", "stats"}
        for key in forbidden:
            self.assertNotIn(
                key,
                result,
                f"summary 不能透出 {key!r}（可能含敏感字段或过于详细）",
            )

    def test_returns_none_on_exception(self) -> None:
        """notification_manager.get_status 抛时必须 graceful 返回 None。"""
        from ai_intervention_agent.notification_manager import notification_manager

        with patch.object(
            notification_manager,
            "get_status",
            side_effect=RuntimeError("simulated notification manager failure"),
        ):
            result = system_module._safe_notification_summary()
            self.assertIsNone(
                result,
                "notification_manager.get_status 异常时必须返回 None",
            )

    def test_returns_none_when_status_returns_non_dict(self) -> None:
        """get_status 返回非 dict（破坏契约）时 helper 必须 graceful 返回 None。"""
        from ai_intervention_agent.notification_manager import notification_manager

        with patch.object(
            notification_manager,
            "get_status",
            return_value="not a dict",
        ):
            result = system_module._safe_notification_summary()
            self.assertIsNone(
                result,
                "get_status 返回非 dict 时必须 graceful 返回 None",
            )

    def test_missing_status_collections_fall_back_without_sensitive_fields(
        self,
    ) -> None:
        """status 缺 providers/stats 时仍返回安全空摘要。"""
        from ai_intervention_agent.notification_manager import notification_manager

        with patch.object(
            notification_manager,
            "get_status",
            return_value={"enabled": True, "queue_size": 2},
        ):
            result = system_module._safe_notification_summary(now=1234.5)

        self.assertIsNotNone(result)
        assert result is not None
        self.assertEqual(result["providers_count"], 0)
        self.assertEqual(result["delivery_success_rate"], None)
        self.assertEqual(result["events_finalized"], 0)
        self.assertEqual(result["events_in_flight"], 0)
        self.assertNotIn("config", result)
        self.assertNotIn("stats", result)

    def test_summary_does_not_use_eager_collection_fallbacks(self) -> None:
        import inspect

        source = inspect.getsource(system_module._safe_notification_summary)

        self.assertNotIn('status.get("providers", [])', source)
        self.assertNotIn('status.get("stats", {})', source)
        self.assertNotIn('stats.get("providers", {})', source)
        self.assertIn('providers = status.get("providers")', source)
        self.assertIn('stats = status.get("stats")', source)

    def test_uses_supplied_now_for_per_provider_ages(self) -> None:
        """调用方传入 ``now`` 时，provider age 计算不得再次读取 wall-clock。"""
        from ai_intervention_agent.notification_manager import notification_manager

        providers_stats = {
            "bark": {
                "attempts": 1,
                "success": 1,
                "failure": 0,
                "last_success_at": 1230.0,
            }
        }
        status = {
            "enabled": True,
            "providers": ["bark"],
            "queue_size": 0,
            "stats": {
                "delivery_success_rate": 1.0,
                "events_finalized": 1,
                "events_in_flight": 0,
                "providers": providers_stats,
            },
        }

        with (
            patch.object(notification_manager, "get_status", return_value=status),
            patch.object(
                system_module,
                "_safe_per_provider_snapshot",
                return_value={"bark": {"attempts": 1}},
            ) as per_provider_snapshot,
        ):
            result = system_module._safe_notification_summary(now=1234.5)

        self.assertIsNotNone(result)
        assert result is not None
        self.assertEqual({"bark": {"attempts": 1}}, result["per_provider"])
        per_provider_snapshot.assert_called_once_with(providers_stats, 1234.5)


# ---------------------------------------------------------------------------
# 4. status 决策：notification 健康度参与 degraded 判定
# ---------------------------------------------------------------------------


class TestStatusDecisionConsidersNotificationHealth(unittest.TestCase):
    """notification 子健康度必须参与 degraded 决策（在源码层面有体现）。"""

    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_handler_references_notification_in_degraded_decision(self) -> None:
        """``notif_degraded`` 变量 / 注入必须出现在决策块。"""
        self.assertIn(
            "notif_degraded",
            self.body,
            "status 决策必须考虑 notification 健康度",
        )

    def test_finalized_threshold_documented(self) -> None:
        """门槛 ``30`` 个 finalized 必须在源码里有体现，避免被无意改成低门槛。"""
        # 既要有 ``finalized >= 30``，又要有 0.8 success_rate 比较
        self.assertRegex(
            self.body,
            r"finalized\s*>=\s*30",
            "门槛 30 finalized 是反误判设计，必须保留",
        )
        self.assertIn(
            "0.8",
            self.body,
            "成功率门槛 0.8 是既定设计，必须保留",
        )


# 5. 静态 payload 契约（不做重型 Flask 集成）
# WebFeedbackUI 构造成本高；源码契约 + helper 单测覆盖字段与异常路径。


class TestPayloadStructureContract(unittest.TestCase):
    """payload 字面量须含 notification 与顶层新字段。"""

    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_payload_dict_contains_version_key(self) -> None:
        m = re.search(r'"version":\s*_safe_project_version\(\)', self.body)
        self.assertIsNotNone(
            m,
            'payload dict literal 必须有 ``"version": _safe_project_version()`` '
            "（value 必须走 helper，不能 inline）",
        )

    def test_payload_dict_contains_uptime_seconds_key(self) -> None:
        m = re.search(r'"uptime_seconds":\s*_safe_uptime_seconds\(\)', self.body)
        self.assertIsNotNone(
            m,
            'payload dict literal 必须有 ``"uptime_seconds": _safe_uptime_seconds()`` '
            "（value 必须走 helper）",
        )

    def test_payload_dict_contains_config_file_path_key(self) -> None:
        m = re.search(r'"config_file_path":\s*_safe_config_file_path\(\)', self.body)
        self.assertIsNotNone(
            m,
            'payload dict literal 必须有 ``"config_file_path": '
            "_safe_config_file_path()`` （value 必须走 helper，"
            "不能 inline get_config）",
        )


# ---------------------------------------------------------------------------
# 6. 文档更新检查（OpenAPI 里必须提到新字段）
# ---------------------------------------------------------------------------


class TestSwaggerDocsIncludeTheNewFields(unittest.TestCase):
    """OpenAPI 描述须列出 health 新字段。"""

    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_docstring_mentions_version_field(self) -> None:
        self.assertIn(
            "``version``",
            self.body,
            "OpenAPI 文档必须描述 version 字段",
        )

    def test_docstring_mentions_uptime_seconds_field(self) -> None:
        self.assertIn(
            "``uptime_seconds``",
            self.body,
            "OpenAPI 文档必须描述 uptime_seconds 字段",
        )

    def test_docstring_mentions_config_file_path_field(self) -> None:
        self.assertIn(
            "``config_file_path``",
            self.body,
            "OpenAPI 文档必须描述 config_file_path 字段",
        )


if __name__ == "__main__":
    unittest.main()
