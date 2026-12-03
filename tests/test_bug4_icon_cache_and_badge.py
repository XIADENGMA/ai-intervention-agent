"""静态扫描：SW 离线图标恢复、通知 badge 默认关闭、favicon 角标代码清除。

* ``handleCacheFirst`` 在 ``fetch`` 失败时返回 503 ``X-AIIA-SW-Offline`` 或 stale cache，不 reject。
* ``web_ui.html`` 的 ``/icons/...`` 链接带 ``?v={{ version }}``。
* ``notification-manager.js`` 仅在调用方传入非空 ``badge`` 时写入该字段。
* ``main.css`` 不含遗留 ``.task-count-badge`` / ``pulse-badge``。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
SW_JS = STATIC_JS / "notification-service-worker.js"
TEMPLATE_HTML = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
)
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


class TestServiceWorkerOfflineResilient(unittest.TestCase):
    """``handleCacheFirst`` 必须在 ``fetch`` 抛错时降级到 503 兜底，
    而非 reject promise（后者会让浏览器标记资源 broken）。"""

    def setUp(self) -> None:
        self.source = _read(SW_JS)

    def test_handle_cache_first_wraps_fetch_in_try_catch(self) -> None:
        """``handleCacheFirst`` 内部的 ``fetch(request)`` 必须被 try/catch 包裹。"""
        # 锁住"网络拉取 + 异步写 cache"段落里有 try { networkResponse = await fetch
        match = re.search(
            r"function\s+handleCacheFirst\(\s*request\s*(?:,\s*event)?\s*\)\s*\{(?P<body>.*?)\n\}\s*\n",
            self.source,
            re.DOTALL,
        )
        assert match is not None, "无法定位 handleCacheFirst 函数体；测试需要更新正则"
        body = match.group("body")
        # fetch must sit inside try/catch
        self.assertRegex(
            body,
            r"try\s*\{[^}]*networkResponse\s*=\s*await\s+fetch\(request\)",
            "handleCacheFirst 中 fetch(request) 必须包裹在 try/catch 内，"
            "否则离线场景下 promise reject 会让浏览器把图标标记为永久失败",
        )

    def test_offline_fallback_returns_503_not_reject(self) -> None:
        """fetch 失败兜底必须用 ``makeOfflineResponse`` 返回 503，而非 throw。"""
        self.assertIn(
            "makeOfflineResponse(",
            self.source,
            "SW 必须暴露 makeOfflineResponse helper 用于离线兜底",
        )
        # makeOfflineResponse 必须返回 status 503
        match = re.search(
            r"function\s+makeOfflineResponse\([^)]*\)\s*\{(?P<body>.*?)\n\}\s*\n",
            self.source,
            re.DOTALL,
        )
        assert match is not None, "找不到 makeOfflineResponse 函数定义"
        body = match.group("body")
        self.assertIn(
            "status: 503",
            body,
            "makeOfflineResponse 必须返回 status: 503（Service Unavailable）"
            "而非 404，避免浏览器把资源标记为永久缺失",
        )

    def test_offline_response_carries_diagnostic_header(self) -> None:
        """503 Response 应带 ``X-AIIA-SW-Offline`` header，便于排查与监控。"""
        self.assertIn(
            "X-AIIA-SW-Offline",
            self.source,
            "离线兜底 Response 应带 X-AIIA-SW-Offline 诊断 header",
        )


class TestHtmlIconCacheBusting(unittest.TestCase):
    """所有 ``/icons/...`` link 必须带 ``?v={{ version }}`` query。"""

    def setUp(self) -> None:
        self.source = _read(TEMPLATE_HTML)

    def test_all_icon_links_have_cache_bust_query(self) -> None:
        # 匹配所有 href="/icons/..." 模式
        hrefs = re.findall(r'href="(/icons/[^"]+)"', self.source)
        self.assertGreater(
            len(hrefs),
            0,
            "web_ui.html 应至少声明一个 /icons/... link（favicon / apple-touch-icon 等）",
        )
        for href in hrefs:
            self.assertIn(
                "?v={{ version }}",
                href,
                f"图标 href {href!r} 必须带 ?v={{{{ version }}}} cache-busting query，"
                "否则 service worker 静态缓存会先返回旧版本再后台刷新",
            )

    def test_manifest_link_no_cache_bust(self) -> None:
        """``manifest.webmanifest`` link 不需要 cache-busting（route 级 1h cache）。"""
        # 仅断言 manifest link 仍存在；不强制其有/无 ?v 查询
        self.assertRegex(
            self.source,
            r'<link\s+rel="manifest"\s+href="/manifest\.webmanifest"',
            "manifest link 应保留（与 PWA 安装相关）",
        )


class TestCssLegacyBadgePurged(unittest.TestCase):
    """``main.css`` 中遗留的 ``.task-count-badge`` + ``@keyframes pulse-badge`` 必须被清除。"""

    def setUp(self) -> None:
        self.source = _read(MAIN_CSS)

    def test_task_count_badge_selector_removed(self) -> None:
        self.assertNotRegex(
            self.source,
            r"\.task-count-badge\s*\{",
            "main.css 中 ``.task-count-badge`` 选择器应已被移除（dead code，"
            "对应 DOM/JS 早已删除）",
        )

    def test_pulse_badge_keyframes_removed(self) -> None:
        self.assertNotRegex(
            self.source,
            r"@keyframes\s+pulse-badge\s*\{",
            "main.css 中 ``@keyframes pulse-badge`` 应已被移除（对应"
            "``.task-count-badge`` 选择器已删，keyframes 失去意义）",
        )


if __name__ == "__main__":
    unittest.main()
