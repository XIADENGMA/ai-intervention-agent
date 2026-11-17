"""Service Worker 缓存一致性：Flask 路由、SW 常量与运行时响应须对齐。

SW 脚本须不被长期缓存；``STATIC_CACHE_NAME`` / ``OFFLINE_CACHE_NAME`` 命名规范；
``activate`` 清理旧 cache；``OFFLINE_FALLBACK_URL`` 与 ``/offline.html`` 一致。
Flask test client 验证 ``/notification-service-worker.js`` 与 ``/offline.html`` 头与可达性。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SW_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-service-worker.js"
)
STATIC_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "static.py"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


# Layer 2: Service Worker JS


class TestServiceWorkerDocumentationContract(unittest.TestCase):
    """SW navigation 离线兜底实现的代码特征。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(SW_JS)

    def test_navigation_offline_fallback_implemented(self) -> None:
        """SW 必须保留 navigation 请求的离线兜底实现。"""
        self.assertIn(
            "request.mode === 'navigate'",
            self.src,
            "SW 必须按 navigation 请求分流做 offline fallback",
        )

    def test_navigation_fallback_serves_offline_page(self) -> None:
        """Navigation 兜底须回落到缓存的离线页面。"""
        stale_claims = [
            "OFFLINE_FALLBACK",
        ]
        for claim in stale_claims:
            self.assertIn(
                claim,
                self.src,
                f"SW 缺少离线兜底实现特征: {claim!r}",
            )


class TestServiceWorkerCacheNaming(unittest.TestCase):
    """Layer 2: SW JS 常量 ``STATIC_CACHE_NAME`` / ``OFFLINE_CACHE_NAME`` 命名规范。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(SW_JS)

    def test_static_cache_name_matches_aiia_static_vN(self) -> None:
        """``STATIC_CACHE_NAME`` 必须匹配 ``aiia-static-v\\d+``。"""
        m = re.search(
            r"""const\s+STATIC_CACHE_NAME\s*=\s*['"]([^'"]+)['"]""",
            self.src,
        )
        self.assertIsNotNone(m, "SW 必须含 STATIC_CACHE_NAME 常量")
        assert m is not None
        cache_name = m.group(1)
        self.assertRegex(
            cache_name,
            r"^aiia-static-v\d+$",
            f"STATIC_CACHE_NAME 必须匹配 'aiia-static-v\\d+', 实际 '{cache_name}'",
        )

    def test_offline_cache_name_matches_aiia_offline_vN(self) -> None:
        """``OFFLINE_CACHE_NAME`` 必须匹配 ``aiia-offline-v\\d+``。"""
        m = re.search(
            r"""const\s+OFFLINE_CACHE_NAME\s*=\s*['"]([^'"]+)['"]""",
            self.src,
        )
        self.assertIsNotNone(m, "SW 必须含 OFFLINE_CACHE_NAME 常量")
        assert m is not None
        cache_name = m.group(1)
        self.assertRegex(
            cache_name,
            r"^aiia-offline-v\d+$",
            f"OFFLINE_CACHE_NAME 必须匹配 'aiia-offline-v\\d+', 实际 '{cache_name}'",
        )

    def test_offline_fallback_url_is_offline_html(self) -> None:
        """``OFFLINE_FALLBACK_URL`` 必须是 ``/offline.html``。"""
        m = re.search(
            r"""const\s+OFFLINE_FALLBACK_URL\s*=\s*['"]([^'"]+)['"]""",
            self.src,
        )
        self.assertIsNotNone(m, "SW 必须含 OFFLINE_FALLBACK_URL 常量")
        assert m is not None
        url = m.group(1)
        self.assertEqual(
            url,
            "/offline.html",
            f"OFFLINE_FALLBACK_URL 必须是 '/offline.html', 实际 '{url}'",
        )


class TestServiceWorkerActivateCleanup(unittest.TestCase):
    """Layer 2: SW ``activate`` handler 必须清理两类旧版本 cache 时保留当前版本。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(SW_JS)

    def test_activate_handler_filters_old_static_caches(self) -> None:
        """activate 须 filter ``aiia-static-`` 旧 cache 并保留 ``STATIC_CACHE_NAME``。"""
        # startsWith('aiia-static-')
        self.assertRegex(
            self.src,
            r"startsWith\(\s*['\"]aiia-static-['\"]\s*\)",
            "activate 应 filter 'aiia-static-' 前缀",
        )
        # name !== STATIC_CACHE_NAME keeps current bucket
        self.assertRegex(
            self.src,
            r"name\s*!==\s*STATIC_CACHE_NAME",
            "activate 应保留当前 STATIC_CACHE_NAME (即 name !== STATIC_CACHE_NAME)",
        )

    def test_activate_handler_filters_old_offline_caches(self) -> None:
        """activate 须 filter ``aiia-offline-`` 旧 cache 并保留 ``OFFLINE_CACHE_NAME``。"""
        self.assertRegex(
            self.src,
            r"startsWith\(\s*['\"]aiia-offline-['\"]\s*\)",
            "activate 应 filter 'aiia-offline-' 前缀",
        )
        self.assertRegex(
            self.src,
            r"name\s*!==\s*OFFLINE_CACHE_NAME",
            "activate 应保留当前 OFFLINE_CACHE_NAME",
        )

    def test_activate_handler_calls_caches_delete(self) -> None:
        """activate 须调用 ``caches.delete()`` 清理旧 cache。"""
        self.assertRegex(
            self.src,
            r"caches\.delete\(",
            "activate 应调用 caches.delete() 释放旧 cache",
        )

    def test_install_handler_caches_offline_html(self) -> None:
        """install 须用 ``OFFLINE_CACHE_NAME`` 预缓存 ``OFFLINE_FALLBACK_URL``。"""
        # install opens OFFLINE_CACHE_NAME
        install_section = re.search(
            r"addEventListener\(\s*['\"]install['\"][\s\S]*?addEventListener",
            self.src,
        )
        self.assertIsNotNone(install_section, "应有 install 事件 handler")
        assert install_section is not None
        install_body = install_section.group(0)
        self.assertIn(
            "OFFLINE_CACHE_NAME",
            install_body,
            "install 阶段应使用 OFFLINE_CACHE_NAME",
        )
        self.assertIn(
            "OFFLINE_FALLBACK_URL",
            install_body,
            "install 阶段应预缓存 OFFLINE_FALLBACK_URL",
        )


# Layer 1: Flask SW route


class TestFlaskServiceWorkerRouteConfig(unittest.TestCase):
    """Layer 1: ``serve_notification_service_worker`` 必须强制 SW 自身永远 fresh。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(STATIC_PY)

    def test_serve_notification_service_worker_function_exists(self) -> None:
        """Flask 须注册 ``serve_notification_service_worker``。"""
        self.assertRegex(
            self.src,
            r"def\s+serve_notification_service_worker\s*\(",
            "static.py 应定义 serve_notification_service_worker route handler",
        )

    def test_sw_route_no_cache_directive(self) -> None:
        """SW 路由须设置 ``no-cache, no-store, must-revalidate``。"""
        # serve_notification_service_worker body
        m = re.search(
            r"def\s+serve_notification_service_worker[\s\S]*?(?=def\s+\w|\Z)",
            self.src,
        )
        self.assertIsNotNone(m, "未找到 serve_notification_service_worker 函数体")
        assert m is not None
        body = m.group(0)
        self.assertIn(
            '"no-cache, no-store, must-revalidate"',
            body,
            "SW 路由必须设置 Cache-Control: no-cache, no-store, must-revalidate",
        )

    def test_sw_route_service_worker_allowed_directive(self) -> None:
        """SW 路由须设置 ``Service-Worker-Allowed: /``。"""
        m = re.search(
            r"def\s+serve_notification_service_worker[\s\S]*?(?=def\s+\w|\Z)",
            self.src,
        )
        self.assertIsNotNone(m)
        assert m is not None
        body = m.group(0)
        self.assertRegex(
            body,
            r"""Service-Worker-Allowed.*['"]\s*/\s*['"]""",
            "SW 路由必须设置 Service-Worker-Allowed: /",
        )

    def test_offline_html_route_exists(self) -> None:
        """Flask 须注册 ``serve_offline_html``，与 SW ``OFFLINE_FALLBACK_URL`` 对齐。"""
        self.assertRegex(
            self.src,
            r"def\s+serve_offline_html\s*\(",
            "static.py 应定义 serve_offline_html (SW install 预缓存目标)",
        )
        self.assertRegex(
            self.src,
            r"""@self\.app\.route\(\s*['"]/offline\.html['"]\)""",
            "/offline.html 路由必须注册（与 SW OFFLINE_FALLBACK_URL 对齐）",
        )


# Layer 3: runtime (Flask test client)


class TestRuntimeServiceWorkerCacheConsistency(unittest.TestCase):
    """Layer 3: Flask test client 实发请求验证 SW + offline.html 头确实正确。"""

    @classmethod
    def setUpClass(cls) -> None:
        # Same WebFeedbackUI bootstrap as other route tests
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls.ui = WebFeedbackUI("/tmp/r312_test_project")
        cls.client = cls.ui.app.test_client()

    def test_sw_route_returns_no_cache_header(self) -> None:
        """GET /notification-service-worker.js 须返回 no-cache 头。"""
        # Close response in ``with`` to avoid ResourceWarning on SW file handle
        with self.client.get("/notification-service-worker.js") as resp:
            if resp.status_code == 200:
                cache_control = resp.headers.get("Cache-Control", "")
                self.assertIn(
                    "no-cache",
                    cache_control,
                    f"SW 响应 Cache-Control 必须含 no-cache, 实际 '{cache_control}'",
                )
                self.assertIn(
                    "no-store",
                    cache_control,
                    f"SW 响应 Cache-Control 必须含 no-store, 实际 '{cache_control}'",
                )
                self.assertEqual(
                    resp.headers.get("Service-Worker-Allowed"),
                    "/",
                    "SW 响应必须含 Service-Worker-Allowed: /",
                )

    def test_offline_html_route_returns_200_and_short_cache(self) -> None:
        """GET /offline.html 须 200，Cache-Control 含 max-age=600。"""
        with self.client.get("/offline.html") as resp:
            self.assertEqual(
                resp.status_code,
                200,
                f"/offline.html 必须 200（SW install 预缓存依赖）, 实际 {resp.status_code}",
            )
            cache_control = resp.headers.get("Cache-Control", "")
            self.assertIn(
                "max-age=600",
                cache_control,
                f"/offline.html Cache-Control 应有 max-age=600, 实际 '{cache_control}'",
            )


# Cross-layer: OFFLINE_FALLBACK_URL vs Flask route


class TestCrossLayerUrlConsistency(unittest.TestCase):
    """Cross-layer: SW JS 中 OFFLINE_FALLBACK_URL 与 Flask 路由必须字符串等价。"""

    def test_sw_offline_url_matches_flask_route_string(self) -> None:
        """SW ``OFFLINE_FALLBACK_URL`` 须与 Flask ``/offline.html`` 路由字符串一致。"""
        sw_src = _read(SW_JS)
        py_src = _read(STATIC_PY)

        sw_match = re.search(
            r"""const\s+OFFLINE_FALLBACK_URL\s*=\s*['"]([^'"]+)['"]""",
            sw_src,
        )
        self.assertIsNotNone(sw_match)
        assert sw_match is not None
        sw_url = sw_match.group(1)

        # Flask /offline.html route
        py_match = re.search(
            r"""@self\.app\.route\(\s*['"](/offline\.html)['"]\)""",
            py_src,
        )
        self.assertIsNotNone(py_match, "Flask /offline.html 路由必须存在")
        assert py_match is not None
        py_url = py_match.group(1)

        self.assertEqual(
            sw_url,
            py_url,
            f"SW OFFLINE_FALLBACK_URL ('{sw_url}') 必须等于 Flask 路由 ('{py_url}')",
        )


if __name__ == "__main__":
    unittest.main()
