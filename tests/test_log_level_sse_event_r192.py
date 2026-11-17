"""POST /api/system/log-level 成功后须发出 ``log_level_changed`` SSE 事件。

事件经现有 SSE bus 推送，payload 含旧/新 level、客户端 IP、logger 名；
``emit`` 失败时 POST 仍返回 200（级别已改）。本仓库 Web UI / VS Code 不消费此事件。

用例覆盖：成功 emit 的字段、emit 异常 fail-open、payload 不含 token、校验失败不 emit。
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


class _LogLevelRouteBase(unittest.TestCase):
    """走 ``WebFeedbackUI`` HTTP 测试客户端。"""

    _port: int = 19192
    _ui: Any = None
    _client: Any = None
    _original_root_level: int = logging.WARNING

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls._original_root_level = logging.getLogger().level
        cls._ui = WebFeedbackUI(
            prompt="r192 sse test", task_id="tk-r192", port=cls._port
        )
        cls._ui.app.config["TESTING"] = True
        cls._ui.limiter.enabled = False
        cls._client = cls._ui.app.test_client()

    @classmethod
    def tearDownClass(cls) -> None:
        # 恢复 root logger level，避免污染后续测试
        logging.getLogger().setLevel(cls._original_root_level)

    def setUp(self) -> None:
        # 每个测试前重置 root level，避免上一个测试残留
        logging.getLogger().setLevel(self._original_root_level)

    def _post_log_level(self, level: str, *, client_ip: str = "127.0.0.1") -> Any:
        from ai_intervention_agent.web_ui_routes import system as system_module

        with patch.object(system_module, "_get_client_ip", return_value=client_ip):
            return self._client.post("/api/system/log-level", json={"level": level})


# ---------------------------------------------------------------------------
# 1. Happy path emit
# ---------------------------------------------------------------------------


class TestHappyPathEmit(_LogLevelRouteBase):
    def test_emit_called_once_on_success(self) -> None:
        from ai_intervention_agent.web_ui_routes import task as task_module

        with patch.object(task_module._sse_bus, "emit") as mock_emit:
            resp = self._post_log_level("DEBUG")

        self.assertEqual(resp.status_code, 200)
        self.assertEqual(mock_emit.call_count, 1)

    def test_emit_uses_log_level_changed_event_type(self) -> None:
        from ai_intervention_agent.web_ui_routes import task as task_module

        with patch.object(task_module._sse_bus, "emit") as mock_emit:
            self._post_log_level("INFO")

        event_type, _payload = mock_emit.call_args.args
        self.assertEqual(event_type, "log_level_changed")

    def test_emit_payload_has_all_fields(self) -> None:
        from ai_intervention_agent.web_ui_routes import task as task_module

        with patch.object(task_module._sse_bus, "emit") as mock_emit:
            self._post_log_level("WARNING")

        _, payload = mock_emit.call_args.args
        self.assertIn("old_level", payload)
        self.assertIn("new_level", payload)
        self.assertIn("logger", payload)
        self.assertIn("changed_by", payload)

    def test_emit_new_level_matches_apply_result(self) -> None:
        from ai_intervention_agent.web_ui_routes import task as task_module

        with patch.object(task_module._sse_bus, "emit") as mock_emit:
            resp = self._post_log_level("ERROR")

        result = resp.get_json()
        _, payload = mock_emit.call_args.args
        self.assertEqual(payload["new_level"], result["new_level"])


# ---------------------------------------------------------------------------
# 2. Fail-open behavior
# ---------------------------------------------------------------------------


class TestFailOpenBehavior(_LogLevelRouteBase):
    def test_post_returns_200_when_emit_raises(self) -> None:
        from ai_intervention_agent.web_ui_routes import task as task_module

        with patch.object(
            task_module._sse_bus,
            "emit",
            side_effect=RuntimeError("SSE blown up"),
        ):
            resp = self._post_log_level("DEBUG")

        # emit 失败时 POST 仍应返回 200
        self.assertEqual(resp.status_code, 200)
        body = resp.get_json()
        self.assertTrue(body["success"])

    def test_log_level_actually_changed_despite_emit_failure(self) -> None:
        from ai_intervention_agent.web_ui_routes import task as task_module

        before = logging.getLogger().level
        with patch.object(
            task_module._sse_bus,
            "emit",
            side_effect=RuntimeError("SSE blown up"),
        ):
            self._post_log_level("DEBUG")

        # SSE emit 失败 ≠ log level 没改；后者已经在 emit 之前完成
        after = logging.getLogger().level
        self.assertEqual(after, logging.DEBUG)
        self.assertNotEqual(after, before)

    def test_emit_exception_logged_at_debug(self) -> None:
        from ai_intervention_agent.web_ui_routes import system as system_module
        from ai_intervention_agent.web_ui_routes import task as task_module

        with (
            patch.object(
                task_module._sse_bus,
                "emit",
                side_effect=RuntimeError("SSE blown up"),
            ),
            patch.object(system_module.logger, "debug") as mock_debug,
        ):
            self._post_log_level("INFO")

        # debug log 应被调用过至少一次（emit 异常路径）
        # 注意：可能有其他 debug log，找含 "log_level_changed SSE emit failed" 的
        emit_failed_logs = [
            call
            for call in mock_debug.call_args_list
            if "log_level_changed SSE emit failed" in str(call.args[0])
        ]
        self.assertEqual(
            len(emit_failed_logs),
            1,
            f"expected 1 emit-failed debug log, got {len(emit_failed_logs)}",
        )


# ---------------------------------------------------------------------------
# 3. PII / security contract
# ---------------------------------------------------------------------------


class TestPiiSecurityContract(_LogLevelRouteBase):
    def test_changed_by_is_client_ip(self) -> None:
        # 测 changed_by 须为真实 client IP；mock _is_authorized 避免鉴权干扰
        from ai_intervention_agent.web_ui_routes import system as system_module
        from ai_intervention_agent.web_ui_routes import task as task_module

        with (
            patch.object(system_module, "_get_client_ip", return_value="192.168.1.42"),
            patch.object(system_module, "_is_authorized", return_value=True),
            patch.object(task_module._sse_bus, "emit") as mock_emit,
        ):
            self._client.post("/api/system/log-level", json={"level": "DEBUG"})

        self.assertEqual(mock_emit.call_count, 1)
        _, payload = mock_emit.call_args.args
        self.assertEqual(payload["changed_by"], "192.168.1.42")

    def test_payload_does_not_contain_token_string(self) -> None:
        # 即使请求带 token 头，SSE payload 也不应回传 token 字符串
        from ai_intervention_agent.web_ui_routes import system as system_module
        from ai_intervention_agent.web_ui_routes import task as task_module

        bad_token = "super-secret-token-do-not-leak-32xx"
        with (
            patch.object(system_module, "_get_client_ip", return_value="127.0.0.1"),
            patch.object(task_module._sse_bus, "emit") as mock_emit,
        ):
            self._client.post(
                "/api/system/log-level",
                json={"level": "DEBUG"},
                headers={"X-API-Token": bad_token},
            )

        if mock_emit.called:
            _, payload = mock_emit.call_args.args
            # 序列化 payload 全部 str，断言不包含 token
            payload_str = repr(payload)
            self.assertNotIn(bad_token, payload_str)

    def test_emit_not_called_on_400_validation_failure(self) -> None:
        from ai_intervention_agent.web_ui_routes import task as task_module

        with patch.object(task_module._sse_bus, "emit") as mock_emit:
            resp = self._post_log_level("INVALID_LEVEL")

        self.assertEqual(resp.status_code, 400)
        # level 校验失败 → log level 没改 → 不应 emit
        self.assertEqual(mock_emit.call_count, 0)


if __name__ == "__main__":  # pragma: no cover
    unittest.main()
