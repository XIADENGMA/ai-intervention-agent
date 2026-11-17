"""``api_token_rotated_at`` 在 token 清空时一并 cascade-clear。

手动把 ``api_token`` 置空却留下 ``api_token_rotated_at`` 时，
``GET /api/system/api-token-info`` 会报 ``has_token=false`` 却仍带轮换时间与
``age_seconds``，仪表盘会误报「很久未轮换」。

``_validate_network_security_config`` 在 normalize 后检查：token 为空而
``api_token_rotated_at`` 仍非空则打 warning 并清空时间戳。不变量：两者同空或
同有。再次 normalize 幂等。

覆盖 ``_validate_network_security_config``、``update_network_security_config``、
``/api/system/api-token-info`` 与幂等 warning 行为。
"""

from __future__ import annotations

import logging
import sys
import unittest
from contextlib import contextmanager
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any
from unittest.mock import patch

# ``EnhancedLogger`` 不向 root 传播；patch ``logger.warning`` 收集 warning 文本。


@contextmanager
def capture_ns_warnings() -> Any:
    """捕获 ``config_modules.network_security`` 模块内 ``logger.warning(...)``
    调用的 message。yield 一个 list, ctx 退出时 list 含全部 warning text。"""
    from ai_intervention_agent.config_modules import network_security as ns_module

    captured: list[str] = []
    original_warning = ns_module.logger.warning

    def _record(msg: str, *args: Any, **kwargs: Any) -> None:
        captured.append(msg)
        original_warning(msg, *args, **kwargs)

    with patch.object(ns_module.logger, "warning", side_effect=_record):
        yield captured


REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))


def _valid_ts(days_ago: int = 30) -> str:
    """生成 N 天前的 ISO-8601 UTC 时间戳（默认 30 天前）。"""
    return (
        (datetime.now(UTC) - timedelta(days=days_ago))
        .isoformat()
        .replace("+00:00", "Z")
    )


# Direct normalize path


class TestDirectNormalize(unittest.TestCase):
    """``_validate_network_security_config(raw)`` 应该自带 cascade-clear。"""

    def _get_manager(self) -> Any:
        from ai_intervention_agent import config_manager as cm

        return cm.get_config()

    def test_ghost_state_token_empty_rotated_at_set(self) -> None:
        """空 token 且 ``rotated_at`` 非空时被 cascade-clear。"""
        mgr = self._get_manager()
        ts = _valid_ts(days_ago=60)
        with capture_ns_warnings() as warnings:
            result = mgr._validate_network_security_config(
                {
                    "api_token": "",
                    "api_token_rotated_at": ts,
                }
            )
        self.assertEqual(result["api_token"], "")
        self.assertEqual(
            result["api_token_rotated_at"],
            "",
            "cascade-clear: rotated_at must be empty when token is empty",
        )
        # warning 提到 cascade-clear
        warnings_text = " ".join(warnings).lower()
        self.assertIn("cascade-clear", warnings_text)

    def test_short_token_normalized_to_empty_also_cascades(self) -> None:
        """边界：raw token 长度 < 16 → _validate 视作未设置 → rotated_at 也清。"""
        mgr = self._get_manager()
        result = mgr._validate_network_security_config(
            {
                "api_token": "too-short",  # < 16 chars → normalized to ""
                "api_token_rotated_at": _valid_ts(),
            }
        )
        self.assertEqual(result["api_token"], "")
        self.assertEqual(result["api_token_rotated_at"], "")

    def test_whitespace_only_token_cascades(self) -> None:
        """边界：全空白 token → strip 后变空 → rotated_at 也清。"""
        mgr = self._get_manager()
        result = mgr._validate_network_security_config(
            {
                "api_token": "   \t\n  ",
                "api_token_rotated_at": _valid_ts(),
            }
        )
        self.assertEqual(result["api_token"], "")
        self.assertEqual(result["api_token_rotated_at"], "")

    def test_valid_token_keeps_rotated_at(self) -> None:
        """正常配对：token + rotated_at 都合法 → 保持不变。"""
        mgr = self._get_manager()
        ts = _valid_ts(days_ago=10)
        result = mgr._validate_network_security_config(
            {
                "api_token": "x" * 32,
                "api_token_rotated_at": ts,
            }
        )
        self.assertEqual(result["api_token"], "x" * 32)
        self.assertEqual(result["api_token_rotated_at"], ts)

    def test_empty_token_empty_rotated_at_no_warning(self) -> None:
        """全空状态：不触发 cascade-clear warning（避免日志 noise）。"""
        mgr = self._get_manager()
        with capture_ns_warnings() as warnings:
            result = mgr._validate_network_security_config(
                {"api_token": "", "api_token_rotated_at": ""}
            )
        self.assertEqual(result["api_token"], "")
        self.assertEqual(result["api_token_rotated_at"], "")
        # 全空配对不应再打 cascade-clear warning。
        cascade_warnings = [w for w in warnings if "cascade-clear" in w.lower()]
        self.assertEqual(
            cascade_warnings,
            [],
            "empty token + empty rotated_at should NOT trigger cascade-clear warning",
        )


# Incremental update path


class TestIncrementalUpdate(unittest.TestCase):
    """``update_network_security_config(updates)`` 应该 cascade。"""

    @classmethod
    def setUpClass(cls) -> None:
        # 类级：确保 config 管理器可用
        from ai_intervention_agent import config_manager as cm

        cls.cfg = cm.get_config()

    def setUp(self) -> None:
        # 每个 test 开始：设置一对 valid token + rotated_at
        self.original_ns = self.cfg.get_network_security_config()
        self.cfg.update_network_security_config(
            {"api_token": "y" * 32, "api_token_rotated_at": _valid_ts()}
        )

    def tearDown(self) -> None:
        # 还原：把 token + rotated_at 都清空（不会留 ghost）
        self.cfg.update_network_security_config(
            {"api_token": "", "api_token_rotated_at": ""}
        )

    def test_explicit_clear_token_cascades_rotated_at(self) -> None:
        """admin 调 update({"api_token": ""}) 不传 rotated_at → 仍然被清。"""
        self.cfg.update_network_security_config({"api_token": ""})
        ns = self.cfg.get_network_security_config()
        self.assertEqual(ns["api_token"], "")
        self.assertEqual(
            ns["api_token_rotated_at"],
            "",
            "incremental update path must also trigger cascade-clear",
        )

    def test_explicit_clear_both_no_ghost(self) -> None:
        """admin 调 update 同时把 token 和 rotated_at 清空 → 也是一致状态。"""
        self.cfg.update_network_security_config(
            {"api_token": "", "api_token_rotated_at": ""}
        )
        ns = self.cfg.get_network_security_config()
        self.assertEqual(ns["api_token"], "")
        self.assertEqual(ns["api_token_rotated_at"], "")

    def test_set_short_token_cascades(self) -> None:
        """admin 通过 update 设置短 token (< 16) → token 被视作未配置 → rotated_at 也清。"""
        self.cfg.update_network_security_config({"api_token": "short"})
        ns = self.cfg.get_network_security_config()
        self.assertEqual(ns["api_token"], "")
        self.assertEqual(ns["api_token_rotated_at"], "")


# ``/api/system/api-token-info`` 一致性


class TestApiTokenInfoEndpointConsistency(unittest.TestCase):
    """``GET /api/system/api-token-info`` 在 cascade-clear 后应该返回一致状态。"""

    _port: int = 19200
    _ui: Any = None
    _client: Any = None

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls._ui = WebFeedbackUI(
            prompt="r200 cascade test", task_id="tk-r200", port=cls._port
        )
        cls._ui.app.config["TESTING"] = True
        cls._ui.limiter.enabled = False
        cls._client = cls._ui.app.test_client()

    def tearDown(self) -> None:
        from ai_intervention_agent.web_ui_routes import system as system_module

        system_module.get_config().update_network_security_config(
            {"api_token": "", "api_token_rotated_at": ""}
        )

    def test_endpoint_returns_consistent_state_after_cascade(self) -> None:
        """撤销 token 后 endpoint 返回 ``has_token=false``、空 ``rotated_at``、
        ``age_seconds=None``。"""
        from ai_intervention_agent.web_ui_routes import system as system_module

        cfg = system_module.get_config()
        # 写入合法 token 与轮换时间
        cfg.update_network_security_config(
            {"api_token": "z" * 32, "api_token_rotated_at": _valid_ts(days_ago=45)}
        )
        # 只清空 token
        cfg.update_network_security_config({"api_token": ""})
        # 读 api-token-info
        with patch.object(system_module, "_get_client_ip", return_value="127.0.0.1"):
            resp = self._client.get("/api/system/api-token-info")
        body = resp.get_json()
        self.assertEqual(resp.status_code, 200)
        self.assertFalse(body["has_token"])
        # ``rotated_at`` 一并清空
        self.assertEqual(
            body["rotated_at"],
            "",
            "after token revocation, rotated_at must be empty in info "
            "endpoint response (no stale ghost)",
        )
        # ``age_seconds`` 为 null
        self.assertIsNone(body["age_seconds"])

    def test_rotation_endpoint_then_revoke_cascade(self) -> None:
        """先 rotate 再手动清空 token，endpoint 状态一致。"""
        from ai_intervention_agent.web_ui_routes import system as system_module

        with patch.object(system_module, "_get_client_ip", return_value="127.0.0.1"):
            # rotate
            r1 = self._client.post("/api/system/rotate-api-token")
            self.assertEqual(r1.status_code, 200)
            info1 = self._client.get("/api/system/api-token-info").get_json()
            self.assertTrue(info1["has_token"])
            self.assertNotEqual(info1["rotated_at"], "")

            # admin manual clear
            system_module.get_config().update_network_security_config({"api_token": ""})
            info2 = self._client.get("/api/system/api-token-info").get_json()

        self.assertFalse(info2["has_token"])
        self.assertEqual(info2["rotated_at"], "")
        self.assertIsNone(info2["age_seconds"])

    def test_rotation_endpoint_writes_consistent_pair(self) -> None:
        """rotate 后 token 与 ``rotated_at`` 成对；cascade-clear 不误清合法轮换。"""
        from ai_intervention_agent.web_ui_routes import system as system_module

        with patch.object(system_module, "_get_client_ip", return_value="127.0.0.1"):
            r1 = self._client.post("/api/system/rotate-api-token")
            info = self._client.get("/api/system/api-token-info").get_json()
        rotate_body = r1.get_json()
        self.assertEqual(info["rotated_at"], rotate_body["rotated_at"])
        self.assertTrue(info["has_token"])
        self.assertIsNotNone(info["age_seconds"])


# 幂等与 warning 文案


class TestInvariantAndIdempotency(unittest.TestCase):
    """重复 normalize 不重复 cascade-clear warning。"""

    def _get_manager(self) -> Any:
        from ai_intervention_agent import config_manager as cm

        return cm.get_config()

    def test_normalize_is_idempotent(self) -> None:
        """二次 normalize 不应再触发 cascade-clear warning。"""
        mgr = self._get_manager()
        with capture_ns_warnings() as warnings1:
            result1 = mgr._validate_network_security_config(
                {"api_token": "", "api_token_rotated_at": _valid_ts()}
            )
        # 第二次 normalize 不再 warning
        with capture_ns_warnings() as warnings2:
            result2 = mgr._validate_network_security_config(result1)
        self.assertEqual(result1["api_token"], result2["api_token"])
        self.assertEqual(
            result1["api_token_rotated_at"],
            result2["api_token_rotated_at"],
        )
        self.assertEqual(result1["api_token_rotated_at"], "")
        # 仅第一次 warning
        first_cascade = [w for w in warnings1 if "cascade-clear" in w.lower()]
        second_cascade = [w for w in warnings2 if "cascade-clear" in w.lower()]
        self.assertEqual(len(first_cascade), 1, "first normalize should warn once")
        self.assertEqual(
            second_cascade,
            [],
            "second normalize on already-clean state should NOT re-warn",
        )

    def test_cascade_clear_log_includes_specific_marker(self) -> None:
        """cascade-clear warning 含 ``cascade-clear`` 或 ``stale ghost``。"""
        mgr = self._get_manager()
        with capture_ns_warnings() as warnings:
            mgr._validate_network_security_config(
                {"api_token": "", "api_token_rotated_at": _valid_ts()}
            )
        joined = " ".join(warnings).lower()
        self.assertTrue(
            "cascade-clear" in joined or "stale ghost" in joined,
            f"warning must include 'cascade-clear' or 'stale ghost' "
            f"marker for audit grep; got: {joined!r}",
        )


if __name__ == "__main__":  # pragma: no cover
    logging.basicConfig(level=logging.DEBUG)
    unittest.main()
