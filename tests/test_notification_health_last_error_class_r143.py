"""``per_provider.last_error_class`` 把 ``last_error`` 规整为 6 个稳定类。

类：``client_error``、``server_error``、``network_error``、``timeout``、
``not_registered``、``unknown``。HTTP 状态优先于关键字；输出不得含 PII。

覆盖分类函数、snapshot 字段、``/api/system/health`` 与 system.py 文档。
"""

from __future__ import annotations

import sys
import time
import unittest
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.web_ui_routes.system import (
    _HEALTH_ERROR_CLASS_VALUES,
    _HEALTH_PER_PROVIDER_KEYS,
    _classify_last_error,
    _safe_per_provider_snapshot,
)


class TestErrorClassConstants(unittest.TestCase):
    """常量集合契约。"""

    def test_six_classes_in_constant(self):
        self.assertEqual(len(_HEALTH_ERROR_CLASS_VALUES), 6)
        self.assertEqual(
            set(_HEALTH_ERROR_CLASS_VALUES),
            {
                "client_error",
                "server_error",
                "network_error",
                "timeout",
                "not_registered",
                "unknown",
            },
        )

    def test_constant_values_are_lowercase_underscore(self):
        # 与 NotificationType 同款命名：lowercase + underscore 分词
        for v in _HEALTH_ERROR_CLASS_VALUES:
            self.assertEqual(v, v.lower())
            self.assertNotIn(" ", v)
            self.assertNotIn("-", v)


class TestClassifyEmptyInput(unittest.TestCase):
    """None / "" → None；与 last_error_present 同语义。"""

    def test_none_yields_none(self):
        self.assertIsNone(_classify_last_error(None))

    def test_empty_string_yields_none(self):
        self.assertIsNone(_classify_last_error(""))


class TestClassifyHTTPStatusCode(unittest.TestCase):
    """HTTP status code 直接归类。"""

    def test_dict_repr_401_yields_client_error(self):
        s = "{'status_code': 401, 'detail': 'Bark API returned 401'}"
        self.assertEqual(_classify_last_error(s), "client_error")

    def test_dict_repr_403_yields_client_error(self):
        s = "{'status_code': 403, 'detail': 'Forbidden'}"
        self.assertEqual(_classify_last_error(s), "client_error")

    def test_dict_repr_404_yields_client_error(self):
        s = "{'status_code': 404, 'detail': 'Not Found'}"
        self.assertEqual(_classify_last_error(s), "client_error")

    def test_dict_repr_500_yields_server_error(self):
        s = "{'status_code': 500, 'detail': 'Internal'}"
        self.assertEqual(_classify_last_error(s), "server_error")

    def test_dict_repr_503_yields_server_error(self):
        s = "{'status_code': 503, 'detail': 'Bad Gateway'}"
        self.assertEqual(_classify_last_error(s), "server_error")

    def test_bare_http_400_in_message(self):
        # 没 dict 包装的裸状态码也能识别
        s = "HTTP 401 Unauthorized: Bark device key invalid"
        self.assertEqual(_classify_last_error(s), "client_error")

    def test_bare_http_500_in_message(self):
        s = "500 Internal Server Error from upstream"
        self.assertEqual(_classify_last_error(s), "server_error")


class TestClassifyNotRegistered(unittest.TestCase):
    """``provider_not_registered`` 是 NotificationManager 的固定哨兵字符串。"""

    def test_provider_not_registered_recognized(self):
        self.assertEqual(
            _classify_last_error("provider_not_registered"), "not_registered"
        )

    def test_uppercase_provider_not_registered_recognized(self):
        # 实际写入是 lowercase，但容错：未来若变大写也能识别
        self.assertEqual(
            _classify_last_error("Provider_Not_Registered"), "not_registered"
        )


class TestClassifyTimeoutAndNetwork(unittest.TestCase):
    """无 status code 时按关键字归类。"""

    def test_connection_timeout_yields_timeout(self):
        self.assertEqual(_classify_last_error("Connection timeout"), "timeout")

    def test_request_timed_out_yields_timeout(self):
        self.assertEqual(
            _classify_last_error("Request timed out after 30 seconds"), "timeout"
        )

    def test_httpx_timeout_exception(self):
        self.assertEqual(
            _classify_last_error("httpx.TimeoutException: read timeout"), "timeout"
        )

    def test_connection_refused_yields_network(self):
        self.assertEqual(
            _classify_last_error("Connection refused on port 443"), "network_error"
        )

    def test_dns_failure_yields_network(self):
        self.assertEqual(
            _classify_last_error("DNS lookup failed for api.day.app"), "network_error"
        )

    def test_name_resolution_yields_network(self):
        self.assertEqual(
            _classify_last_error("Name resolution error: ENOTFOUND"), "network_error"
        )

    def test_network_unreachable_yields_network(self):
        self.assertEqual(_classify_last_error("Network unreachable"), "network_error")

    def test_connection_error_class_yields_network(self):
        self.assertEqual(
            _classify_last_error("ConnectionError(); ConnectError"), "network_error"
        )


class TestClassifyPriority(unittest.TestCase):
    """优先级：HTTP status > timeout/network 关键字。"""

    def test_5xx_with_timeout_keyword_yields_server_error(self):
        # 即使消息里有 timeout 字样，5xx 是 HTTP layer 的明确信号，应该优先
        s = "{'status_code': 504, 'detail': 'Gateway timeout'}"
        self.assertEqual(_classify_last_error(s), "server_error")

    def test_4xx_with_network_keyword_yields_client_error(self):
        s = "{'status_code': 401, 'detail': 'Connection refused: invalid auth'}"
        self.assertEqual(_classify_last_error(s), "client_error")


class TestClassifyUnknown(unittest.TestCase):
    """无法归类 → unknown。"""

    def test_random_string_yields_unknown(self):
        self.assertEqual(_classify_last_error("Some unstructured error msg"), "unknown")

    def test_plain_word_yields_unknown(self):
        self.assertEqual(_classify_last_error("oops"), "unknown")


class TestPIIBoundary(unittest.TestCase):
    """PII 边界：last_error_class 永远是 6 个泛化字符串之一，不漏原文本。"""

    def test_classify_with_device_key_secret(self):
        evil = (
            "{'status_code': 401, 'detail': 'Bark API failed: "
            "device_key=SECRET_KEY_DO_NOT_LEAK'}"
        )
        result = _classify_last_error(evil)
        self.assertEqual(result, "client_error")
        # 输出严格在 6 个值里
        self.assertIn(result, _HEALTH_ERROR_CLASS_VALUES)
        # 输出永不含 PII 子串
        assert result is not None
        self.assertNotIn("SECRET_KEY", result)
        self.assertNotIn("device_key", result)

    def test_classify_with_bark_url_path(self):
        evil = (
            "{'status_code': 500, 'detail': 'POST https://api.day.app/SOMETOKEN/push'}"
        )
        result = _classify_last_error(evil)
        self.assertEqual(result, "server_error")
        assert result is not None
        self.assertNotIn("api.day.app", result)
        self.assertNotIn("SOMETOKEN", result)

    def test_classify_with_bark_token(self):
        evil = "BARK_TOKEN_LEAKED HTTP 403 Forbidden"
        result = _classify_last_error(evil)
        self.assertEqual(result, "client_error")
        assert result is not None
        self.assertNotIn("BARK_TOKEN", result)


class TestSnapshotIntegration(unittest.TestCase):
    """``_safe_per_provider_snapshot`` 输出的 dict 含 ``last_error_class``。"""

    def test_present_true_yields_class_string(self):
        snap = _safe_per_provider_snapshot(
            {
                "bark": {
                    "attempts": 1,
                    "success": 0,
                    "failure": 1,
                    "success_rate": 0.0,
                    "avg_latency_ms": None,
                    "last_success_at": None,
                    "last_failure_at": time.time(),
                    "last_error": "{'status_code': 401, 'detail': '...'}",
                }
            },
            time.time(),
        )
        bark = snap["bark"]
        self.assertIsNotNone(bark)
        assert isinstance(bark, dict)
        self.assertTrue(bark["last_error_present"])
        self.assertEqual(bark["last_error_class"], "client_error")

    def test_present_false_yields_class_none(self):
        snap = _safe_per_provider_snapshot(
            {
                "bark": {
                    "attempts": 1,
                    "success": 1,
                    "failure": 0,
                    "success_rate": 1.0,
                    "avg_latency_ms": 100,
                    "last_success_at": time.time(),
                    "last_failure_at": None,
                    "last_error": None,
                }
            },
            time.time(),
        )
        bark = snap["bark"]
        assert isinstance(bark, dict)
        self.assertFalse(bark["last_error_present"])
        self.assertIsNone(bark["last_error_class"])

    def test_eleven_keys_exact(self):
        snap = _safe_per_provider_snapshot(
            {
                "bark": {
                    "attempts": 1,
                    "success": 0,
                    "failure": 1,
                    "success_rate": 0.0,
                    "last_failure_at": time.time(),
                    "last_error": "Connection refused",
                }
            },
            time.time(),
        )
        bark = snap["bark"]
        assert isinstance(bark, dict)
        # success_streak / failure_streak 与 last_error 字段一并出现在 snapshot
        self.assertEqual(
            set(bark.keys()),
            {
                "attempts",
                "success",
                "failure",
                "success_rate",
                "avg_latency_ms",
                "last_success_age_seconds",
                "last_failure_age_seconds",
                "last_error_present",
                "last_error_class",
                "success_streak",
                "failure_streak",
            },
        )

    def test_class_value_in_constant_set(self):
        # 任何 last_error 输入，得到的 class 都必须在 _HEALTH_ERROR_CLASS_VALUES
        # 内（或 None）。给一组发散的 last_error 喂下去做 randomized 检查。
        cases = [
            "Connection refused",
            "{'status_code': 500}",
            "Random error",
            "provider_not_registered",
            "Read timed out",
            "DNS resolution failed",
            "{'status_code': 401, 'detail': 'X'}",
        ]
        for last_error in cases:
            snap = _safe_per_provider_snapshot(
                {
                    "bark": {
                        "attempts": 1,
                        "failure": 1,
                        "last_error": last_error,
                    }
                },
                time.time(),
            )
            bark = snap["bark"]
            assert isinstance(bark, dict)
            cls = bark["last_error_class"]
            self.assertIn(cls, [*_HEALTH_ERROR_CLASS_VALUES, None])


class TestHealthEndpointIntegration(unittest.TestCase):
    """HTTP /api/system/health 真打：last_error_class 出现在 per_provider 子结构。"""

    _port: int = 19113
    _ui: Any = None
    _client: Any = None

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls._ui = WebFeedbackUI(prompt="r143 health", task_id="rt-r143", port=cls._port)
        cls._ui.app.config["TESTING"] = True
        cls._ui.limiter.enabled = False
        cls._client = cls._ui.app.test_client()

    def test_per_provider_payload_contains_last_error_class_key(self):
        resp = self._client.get("/api/system/health")
        self.assertIn(resp.status_code, (200, 503))
        body = resp.get_json()
        notif_check = body.get("checks", {}).get("notification", {})
        if not notif_check.get("ok"):
            self.skipTest("notification check unavailable, skip per_provider check")
        per_prov = notif_check.get("per_provider", {})
        for ptype in _HEALTH_PER_PROVIDER_KEYS:
            self.assertIn(ptype, per_prov)
            entry = per_prov[ptype]
            if entry is None:
                continue
            self.assertIn("last_error_class", entry)
            cls = entry["last_error_class"]
            # 必须是 6 个值之一或 None
            self.assertIn(cls, [*_HEALTH_ERROR_CLASS_VALUES, None])


class TestSwaggerDocAndSourceInvariants(unittest.TestCase):
    """system.py 文档与源码须列出 ``last_error_class`` 及六个类名。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "system.py"
        ).read_text(encoding="utf-8")

    def test_last_error_class_in_source(self):
        self.assertIn("last_error_class", self.source)

    def test_all_six_class_values_in_source(self):
        for v in (
            "client_error",
            "server_error",
            "network_error",
            "timeout",
            "not_registered",
            "unknown",
        ):
            self.assertIn(v, self.source)

    def test_swagger_documents_priority_order(self):
        # Swagger doc 至少提一个优先级线索（"5xx > 4xx" 或类似）
        self.assertTrue(
            "5xx > 4xx" in self.source or "优先" in self.source,
            "Swagger doc must explain priority order between class values",
        )


if __name__ == "__main__":
    unittest.main()
