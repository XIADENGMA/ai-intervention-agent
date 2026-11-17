"""``GET/POST /api/system/log-level`` 运行时调整 root 日志级别。

``apply_runtime_log_level`` 设置 root 与所有 handler；不写入 config。POST 仅 loopback；
只接受五种标准级别名。GET 任意来源，仅返回级别元数据。
"""

from __future__ import annotations

import logging
import sys
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.enhanced_logging import (
    VALID_LOG_LEVELS,
    apply_runtime_log_level,
    get_current_log_level,
)


def _save_and_restore_root_level() -> int:
    """工具：保存当前 root logger level，用于测试 tearDown 还原。"""
    return logging.getLogger().getEffectiveLevel()


# ---------------------------------------------------------------------------
# 1. get_current_log_level helper
# ---------------------------------------------------------------------------


class TestGetCurrentLogLevel(unittest.TestCase):
    def setUp(self) -> None:
        self._original_level = _save_and_restore_root_level()

    def tearDown(self) -> None:
        logging.getLogger().setLevel(self._original_level)

    def test_returns_three_required_fields(self) -> None:
        snapshot = get_current_log_level()
        self.assertIn("root_level", snapshot)
        self.assertIn("aiia_level", snapshot)
        self.assertIn("valid_levels", snapshot)

    def test_level_fields_are_string_not_int(self) -> None:
        snapshot = get_current_log_level()
        self.assertIsInstance(snapshot["root_level"], str)
        self.assertIsInstance(snapshot["aiia_level"], str)
        # JSON-friendly: client UI 不该再做 reverse-lookup
        self.assertNotEqual(snapshot["root_level"], "")
        self.assertNotEqual(snapshot["aiia_level"], "")

    def test_valid_levels_contains_all_five_enums(self) -> None:
        snapshot = get_current_log_level()
        self.assertEqual(
            list(snapshot["valid_levels"]),
            list(VALID_LOG_LEVELS),
            f"valid_levels 必须正好等于 {VALID_LOG_LEVELS}",
        )


# ---------------------------------------------------------------------------
# 2. apply_runtime_log_level helper
# ---------------------------------------------------------------------------


class TestApplyRuntimeLogLevel(unittest.TestCase):
    def setUp(self) -> None:
        self._original_level = _save_and_restore_root_level()

    def tearDown(self) -> None:
        logging.getLogger().setLevel(self._original_level)

    def test_accepts_uppercase_enum(self) -> None:
        result = apply_runtime_log_level("INFO")
        self.assertEqual(result["new_level"], "INFO")
        self.assertEqual(result["logger"], "root")
        self.assertEqual(logging.getLogger().getEffectiveLevel(), logging.INFO)

    def test_case_insensitive(self) -> None:
        apply_runtime_log_level("debug")
        self.assertEqual(logging.getLogger().getEffectiveLevel(), logging.DEBUG)
        apply_runtime_log_level("WaRnInG")
        self.assertEqual(logging.getLogger().getEffectiveLevel(), logging.WARNING)

    def test_invalid_level_raises_value_error(self) -> None:
        before = logging.getLogger().getEffectiveLevel()
        with self.assertRaises(ValueError) as ctx:
            apply_runtime_log_level("LOUD")
        # 错误消息含 valid enum 提示，让 caller 能直接拼回给 client
        self.assertIn("'LOUD'", str(ctx.exception))
        self.assertIn("DEBUG", str(ctx.exception))
        # validation 失败不能让 state 半改半未改
        self.assertEqual(
            logging.getLogger().getEffectiveLevel(),
            before,
            "validation 失败时不应留半改半未改的状态",
        )

    def test_non_string_raises_value_error(self) -> None:
        with self.assertRaises(ValueError):
            apply_runtime_log_level(123)  # type: ignore[arg-type]  # ty: ignore[invalid-argument-type]
        with self.assertRaises(ValueError):
            apply_runtime_log_level(None)  # type: ignore[arg-type]  # ty: ignore[invalid-argument-type]

    def test_returns_old_and_new_level_names(self) -> None:
        apply_runtime_log_level("WARNING")
        result = apply_runtime_log_level("ERROR")
        self.assertEqual(result["old_level"], "WARNING")
        self.assertEqual(result["new_level"], "ERROR")
        self.assertEqual(result["logger"], "root")

    def test_root_logger_level_updates_immediately(self) -> None:
        apply_runtime_log_level("CRITICAL")
        self.assertEqual(logging.getLogger().getEffectiveLevel(), logging.CRITICAL)
        apply_runtime_log_level("DEBUG")
        self.assertEqual(logging.getLogger().getEffectiveLevel(), logging.DEBUG)


# ---------------------------------------------------------------------------
# 3. HTTP endpoint contract: GET + POST
# ---------------------------------------------------------------------------


class _LogLevelRouteBase(unittest.TestCase):
    """复用其他 system 端点测试的 fixture 模式。"""

    _port: int = 19188
    _ui: Any = None
    _client: Any = None
    _saved_level: int = logging.WARNING

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls._ui = WebFeedbackUI(
            prompt="log-level route test", task_id="ll-rt", port=cls._port
        )
        cls._ui.app.config["TESTING"] = True
        cls._ui.limiter.enabled = False
        cls._client = cls._ui.app.test_client()
        cls._saved_level = logging.getLogger().getEffectiveLevel()

    @classmethod
    def tearDownClass(cls) -> None:
        # 测试结束后恢复 root logger level，避免污染其他 test module
        logging.getLogger().setLevel(cls._saved_level)


class TestGetLogLevelEndpoint(_LogLevelRouteBase):
    def test_get_returns_200_for_any_source(self) -> None:
        # GET 不限制来源；payload 不含 PII
        with patch(
            "ai_intervention_agent.web_ui_routes.system._get_client_ip",
            return_value="192.168.1.5",
        ):
            resp = self._client.get("/api/system/log-level")
        self.assertEqual(resp.status_code, 200)

    def test_get_returns_expected_payload_shape(self) -> None:
        resp = self._client.get("/api/system/log-level")
        self.assertEqual(resp.status_code, 200)
        body = resp.get_json()
        self.assertTrue(body["success"])
        self.assertIn("root_level", body)
        self.assertIn("aiia_level", body)
        self.assertIn("valid_levels", body)
        self.assertEqual(list(body["valid_levels"]), list(VALID_LOG_LEVELS))

    def test_get_does_not_require_payload(self) -> None:
        # body 留空也应 200（GET 语义）
        resp = self._client.get("/api/system/log-level")
        self.assertEqual(resp.status_code, 200)


class TestPostLogLevelEndpoint(_LogLevelRouteBase):
    def setUp(self) -> None:
        # 每个 test 之前还原 level，避免 cross-test 串扰
        logging.getLogger().setLevel(self._saved_level)

    def test_post_with_valid_level_from_loopback_returns_200(self) -> None:
        resp = self._client.post("/api/system/log-level", json={"level": "ERROR"})
        self.assertEqual(resp.status_code, 200)
        body = resp.get_json()
        self.assertTrue(body["success"])
        self.assertEqual(body["new_level"], "ERROR")
        self.assertEqual(body["logger"], "root")
        # 立即生效
        self.assertEqual(logging.getLogger().getEffectiveLevel(), logging.ERROR)

    def test_post_from_non_loopback_returns_403(self) -> None:
        before = logging.getLogger().getEffectiveLevel()
        with patch(
            "ai_intervention_agent.web_ui_routes.system._get_client_ip",
            return_value="192.168.1.5",
        ):
            resp = self._client.post("/api/system/log-level", json={"level": "DEBUG"})
        self.assertEqual(resp.status_code, 403)
        body = resp.get_json()
        self.assertFalse(body["success"])
        self.assertIn("loopback", body["error"].lower())
        # 非 loopback 来源不能修改 state
        self.assertEqual(logging.getLogger().getEffectiveLevel(), before)

    def test_post_missing_level_returns_400(self) -> None:
        resp = self._client.post("/api/system/log-level", json={})
        self.assertEqual(resp.status_code, 400)
        body = resp.get_json()
        self.assertFalse(body["success"])
        self.assertIn("level", body["error"].lower())

    def test_post_non_string_level_returns_400(self) -> None:
        resp = self._client.post("/api/system/log-level", json={"level": 123})
        self.assertEqual(resp.status_code, 400)

    def test_post_invalid_level_enum_returns_400_with_valid_hint(self) -> None:
        resp = self._client.post("/api/system/log-level", json={"level": "VERBOSE"})
        self.assertEqual(resp.status_code, 400)
        body = resp.get_json()
        self.assertFalse(body["success"])
        # 错误消息应该提示 valid enum，让 client 不需要 grep code
        self.assertIn("DEBUG", body["error"])


# ---------------------------------------------------------------------------
# 4. Source-level regression guards
# ---------------------------------------------------------------------------


class TestSourceLevelRegressions(unittest.TestCase):
    """源码级回归：POST 必须经 loopback/授权检查，且只接受标准日志级别。"""

    def setUp(self) -> None:
        from ai_intervention_agent.web_ui_routes import system as system_module

        self._source = Path(system_module.__file__).read_text(encoding="utf-8")

    def test_post_endpoint_has_loopback_check(self) -> None:
        # POST 须调用 ``_is_loopback_request()`` 或 ``_is_authorized()``，否则远程可改日志级别。
        import re

        match = re.search(
            r"def system_log_level_post\(\)[\s\S]*?return jsonify",
            self._source,
        )
        self.assertIsNotNone(match)
        assert match is not None
        body = match.group(0)
        # ``_is_loopback_request()`` 或 ``_is_authorized()`` 均可
        has_gate = "_is_loopback_request()" in body or "_is_authorized()" in body
        self.assertTrue(
            has_gate,
            "POST /api/system/log-level 必须有安全门控（_is_loopback_request() 或 _is_authorized()）",
        )

    def test_post_endpoint_has_rate_limit_decorator(self) -> None:
        import re

        match = re.search(
            r'@self\.limiter\.limit\("30 per minute"\)\s*\n\s*def system_log_level_post',
            self._source,
        )
        self.assertIsNotNone(
            match,
            "POST /api/system/log-level 必须用 @self.limiter.limit('30 per minute') 装饰",
        )

    def test_get_endpoint_has_rate_limit_decorator(self) -> None:
        import re

        match = re.search(
            r'@self\.limiter\.limit\("60 per minute"\)\s*\n\s*def system_log_level_get',
            self._source,
        )
        self.assertIsNotNone(
            match,
            "GET /api/system/log-level 必须用 @self.limiter.limit('60 per minute') 装饰",
        )

    def test_handler_docstring_mentions_the_log_level(self) -> None:
        # 让 future grep 能秒定位本块功能
        self.assertRegex(
            self._source,
            r"def system_log_level_(get|post)\(\)[\s\S]{0,800}(日志级别|log.level|root logger)",
            "system_log_level handler docstring 必须说明日志级别语义",
        )


if __name__ == "__main__":  # pragma: no cover
    unittest.main()
