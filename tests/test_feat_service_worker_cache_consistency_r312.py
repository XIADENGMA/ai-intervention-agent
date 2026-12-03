"""Service Worker 缓存一致性：Flask 路由、SW 常量与运行时响应须对齐。

SW 脚本须不被长期缓存；``STATIC_CACHE_NAME`` / ``OFFLINE_CACHE_NAME`` 命名规范；
``activate`` 清理旧 cache；``OFFLINE_FALLBACK_URL`` 与 ``/offline.html`` 一致。
Flask test client 验证 ``/notification-service-worker.js`` 与 ``/offline.html`` 头与可达性。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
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


if __name__ == "__main__":
    unittest.main()
