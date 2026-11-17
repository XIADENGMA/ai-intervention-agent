"""静态扫描：SW 离线图标恢复、通知 badge 默认关闭、favicon 角标代码清除。

* ``handleCacheFirst`` 在 ``fetch`` 失败时返回 503 ``X-AIIA-SW-Offline`` 或 stale cache，不 reject。
* ``web_ui.html`` 的 ``/icons/...`` 链接带 ``?v={{ version }}``。
* ``notification-manager.js`` 仅在调用方传入非空 ``badge`` 时写入该字段。
* ``main.css`` 不含遗留 ``.task-count-badge`` / ``pulse-badge``。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
SW_JS = STATIC_JS / "notification-service-worker.js"
NOTIF_MGR_JS = STATIC_JS / "notification-manager.js"
TEMPLATE_HTML = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
)
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
MULTI_TASK_JS = STATIC_JS / "multi_task.js"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _strip_js_comments(source: str) -> str:
    """剥除 JS 单行 ``// ...`` 与块 ``/* ... */`` 注释，保留代码主体。

    用最朴素的字符级状态机，避免引入额外依赖；不处理 regex literal / 模板
    字符串里的 ``//``，但本仓库源码不在 regex / template literal 里写
    ``badge: ...`` 反模式，所以足够安全。
    """
    out: list[str] = []
    i = 0
    n = len(source)
    in_string: str | None = None
    in_line_comment = False
    in_block_comment = False
    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""
        if in_line_comment:
            if ch == "\n":
                in_line_comment = False
                out.append(ch)
        elif in_block_comment:
            if ch == "*" and nxt == "/":
                in_block_comment = False
                i += 1
        elif in_string is not None:
            out.append(ch)
            if ch == "\\":
                if i + 1 < n:
                    out.append(source[i + 1])
                    i += 1
            elif ch == in_string:
                in_string = None
        else:
            if ch == "/" and nxt == "/":
                in_line_comment = True
                i += 1
            elif ch == "/" and nxt == "*":
                in_block_comment = True
                i += 1
            elif ch in ('"', "'", "`"):
                in_string = ch
                out.append(ch)
            else:
                out.append(ch)
        i += 1
    return "".join(out)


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


class TestNotificationManagerNoDefaultBadge(unittest.TestCase):
    """``notification-manager.js`` 默认不写 badge 字段；调用方显式传非空字符串才写。"""

    def setUp(self) -> None:
        self.source = _read(NOTIF_MGR_JS)

    def test_no_unconditional_badge_assignment(self) -> None:
        """禁止 ``badge: badge || this.config.icon`` 这种无条件兜底赋值。

        匹配前先剥除注释，避免误命中"BUG4 修复说明"里引用的反模式字符串。
        """
        code = _strip_js_comments(self.source)
        self.assertNotRegex(
            code,
            r"badge:\s*badge\s*\|\|\s*this\.config\.icon",
            "禁止 ``badge: badge || this.config.icon`` 模式（BUG4 历史 bug 位置）；"
            "默认不应写 badge 字段，否则 Android Chrome 会显示用户不想要的角标",
        )

    def test_badge_assignment_is_conditional(self) -> None:
        """badge 写入必须走"调用方显式传入非空字符串"的条件分支。"""
        # 匹配模式：if (typeof badge === 'string' && badge) { notificationOptions.badge = badge }
        self.assertRegex(
            self.source,
            r"if\s*\(\s*typeof\s+badge\s*===\s*['\"]string['\"]\s*&&\s*badge\s*\)",
            "badge 应通过 ``if (typeof badge === 'string' && badge)`` 守卫"
            "条件写入，避免默认值污染",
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


class TestMultiTaskJsCleanedUp(unittest.TestCase):
    """``multi_task.js`` 中 ``updateTasksStats`` 内的"旧代码已注释"块应被清理。"""

    def setUp(self) -> None:
        self.source = _read(MULTI_TASK_JS)

    def test_no_commented_out_badge_block(self) -> None:
        # 锁住具体的注释块字符串
        self.assertNotIn(
            "旧代码已注释（徽章功能已移除）",
            self.source,
            "multi_task.js 中 updateTasksStats 的"
            '"旧代码已注释" 块应被清理（dead comment 增加阅读负担）',
        )

    def test_update_tasks_stats_still_exists_as_stub(self) -> None:
        """``updateTasksStats`` 函数本身应保留（兼容 stub），避免破坏现有调用。"""
        self.assertIn(
            "function updateTasksStats(",
            self.source,
            "updateTasksStats 函数应保留（fetchAndApplyTasks 等仍可能调用）",
        )


class TestFaviconDynamicBadgeRemoved(unittest.TestCase):
    """``multi_task.js`` 与 ``multi_task.min.js`` 不得含 favicon 动态角标逻辑。

    ``updateFaviconBadge``、``_faviconState``、``_loadOriginalFavicon`` 及其 minified 调用必须 absent。
    """

    def setUp(self) -> None:
        self.source = _read(MULTI_TASK_JS)
        self.min_source = _read(STATIC_JS / "multi_task.min.js")

    def test_updateFaviconBadge_function_absent(self) -> None:
        self.assertNotIn(
            "updateFaviconBadge",
            self.source,
            "multi_task.js 不应再有 ``updateFaviconBadge`` 函数或调用 "
            "(BUG4 用户偏好：favicon 不要红色角标)",
        )

    def test_faviconState_object_absent(self) -> None:
        self.assertNotIn(
            "_faviconState",
            self.source,
            "multi_task.js 不应再有 ``_faviconState`` 状态对象 "
            "(配套于 updateFaviconBadge 一并清理)",
        )

    def test_loadOriginalFavicon_helper_absent(self) -> None:
        self.assertNotIn(
            "_loadOriginalFavicon",
            self.source,
            "multi_task.js 不应再有 ``_loadOriginalFavicon`` 辅助函数 "
            "(配套于 updateFaviconBadge 一并清理)",
        )

    def test_minified_also_clean(self) -> None:
        """``multi_task.min.js`` 也必须重 minify 干净，避免 stale 产物
        让浏览器继续加载老的角标逻辑。"""
        self.assertNotIn(
            "updateFaviconBadge",
            self.min_source,
            "multi_task.min.js 残留旧的 updateFaviconBadge —— "
            "需要重新跑 scripts/minify_assets.py",
        )
        self.assertNotIn(
            "_faviconState",
            self.min_source,
            "multi_task.min.js 残留旧的 _faviconState —— "
            "需要重新跑 scripts/minify_assets.py",
        )


if __name__ == "__main__":
    unittest.main()
