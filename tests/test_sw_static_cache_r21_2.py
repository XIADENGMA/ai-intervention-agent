"""Service worker static cache and registration invariants (source-text only).

SW file caches stable GET routes, keeps ``notificationclick``, and
``notification-manager.js`` registers SW without tying it to Notification API
support. No jsdom browser E2E.

The Rust cutover removed the Python code that this file tested. The four tests that read the removed page script are gone. The tests of the service worker stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SW_PATH = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-service-worker.js"
)


def _read(p: Path) -> str:
    assert p.is_file(), f"文件缺失：{p}"
    return p.read_text(encoding="utf-8")


# ===========================================================================
# A. SW 源文件结构
# ===========================================================================


class TestServiceWorkerStructure:
    """SW 源文件静态缓存结构 invariants。"""

    def test_static_cache_name_versioned(self) -> None:
        """``STATIC_CACHE_NAME`` 必须带 ``-vN`` 版本号后缀，让升级时
        ``activate`` 阶段能清理旧版本 cache。"""
        text = _read(SW_PATH)
        m = re.search(
            r"const\s+STATIC_CACHE_NAME\s*=\s*['\"](aiia-static-v\d+)['\"]",
            text,
        )
        assert m is not None, (
            "期望 SW 顶部声明 ``const STATIC_CACHE_NAME = 'aiia-static-vN'``，"
            "其中 N 是整数版本号；下一次需要 cache 失效时 bump N，让 activate 清理旧 cache。"
        )

    def test_max_entries_constant_present(self) -> None:
        """缓存大小硬上限必须存在，防止意外无限增长把用户磁盘吃满。"""
        text = _read(SW_PATH)
        assert re.search(r"const\s+MAX_ENTRIES\s*=\s*\d+", text), (
            "期望 SW 顶部声明 ``const MAX_ENTRIES = N``。"
        )

    @pytest.mark.parametrize(
        "expected_pattern",
        [
            r"\^\\/static\\/css\\/",
            r"\^\\/static\\/js\\/",
            r"\^\\/static\\/lottie\\/",
            r"\^\\/static\\/locales\\/",
            r"\^\\/icons\\/",
            r"\^\\/sounds\\/",
            r"\^\\/fonts\\/",
            r"\^\\/manifest\\\.webmanifest\$",
        ],
    )
    def test_cache_first_patterns_cover_all_static_routes(
        self, expected_pattern: str
    ) -> None:
        """CACHE 白名单须覆盖 static.py 里所有稳定内容路由。"""
        text = _read(SW_PATH)
        # SW 里写 ``/^\/static\/css\//``；expected_pattern 把
        # ``\/`` 写成 ``\\/``，raw string 把 backslash 当字面量。
        assert re.search(expected_pattern, text), (
            f"期望 ``CACHE_FIRST_PATTERNS`` 包含正则 ``{expected_pattern}``，"
            "但 SW 源里没找到。"
            "如果是这条路径有意不缓存（比如 ``/sounds/`` 太大），"
            "请在 commit message 里说明并同步更新本测试。"
        )

    def test_fetch_event_listener_present(self) -> None:
        """必须有 fetch 事件监听器，否则 cache 不工作。"""
        text = _read(SW_PATH)
        assert re.search(r"self\.addEventListener\(\s*['\"]fetch['\"]", text), (
            "期望 SW 注册 ``self.addEventListener('fetch', ...)``。"
        )

    def test_method_get_only_guard(self) -> None:
        """只缓存 GET；POST/PUT/DELETE 是状态变更，
        缓存会让用户看到陈旧反馈。"""
        text = _read(SW_PATH)
        assert re.search(r"request\.method\s*!==\s*['\"]GET['\"]", text) or re.search(
            r"request\.method\s*===\s*['\"]GET['\"]", text
        ), (
            "期望 SW fetch handler 显式检查 ``request.method`` 仅 GET 走 cache 路径；"
            "无此守护可能让 POST 请求被错误缓存。"
        )

    def test_same_origin_guard(self) -> None:
        """同源限制：跨域资源不在我们控制下，不应该被冻结。"""
        text = _read(SW_PATH)
        assert re.search(r"url\.origin\s*!==?\s*self\.location\.origin", text), (
            "期望 SW 检查 ``url.origin !== self.location.origin``，拒绝缓存跨域请求。"
        )

    def test_sse_exclusion(self) -> None:
        """SSE 是长连接，不能缓存，否则 EventSource 一直拿到 stale 事件。"""
        text = _read(SW_PATH)
        assert re.search(r"text/event-stream", text), (
            "期望 SW 检测 ``Accept: text/event-stream`` 并跳过缓存路径；"
            "否则 SSE 长连接会被错误缓存。"
        )

    def test_cache_put_has_failure_handler(self) -> None:
        """``cache.put`` 失败（quota exceeded、cache 被清等）不能让响应失败。"""
        text = _read(SW_PATH)
        # 接受两种形式：``.catch(...)`` 或 ``.then(success, failure)``
        assert (
            re.search(r"cache\.put\([^)]*\)\.catch", text)
            or re.search(r"cache\.put\([^)]*\)\.then\([^)]*,\s*\(\s*\)\s*=>", text)
            or re.search(r"cache\.put\([^)]*\)\.then\(\s*\([^)]*\)\s*=>", text)
        ), (
            "期望所有 ``cache.put`` 都有失败兜底（``.catch`` 或 ``.then(_, err)``），"
            "防止 quota exceeded 导致响应失败。"
        )

    def test_static_hit_uses_wait_until_background_revalidate(self) -> None:
        """cache hit 即时返回，``event.waitUntil`` 保活后台刷新。"""
        text = _read(SW_PATH)
        assert "event.respondWith(handleCacheFirst(request, event))" in text
        assert "refreshStaticCache(request, cache)" in text
        assert re.search(r"event\.waitUntil\(\s*refreshPromise\s*\)", text), (
            "期望 cache hit 走 stale-while-revalidate：返回 cached response "
            "的同时用 event.waitUntil(refreshPromise) 保活后台网络刷新。"
        )

    def test_activate_cleans_old_cache_versions(self) -> None:
        """``activate`` 阶段必须清理旧版本 ``aiia-static-*`` cache，
        否则 SW 升级时旧 cache 永远占着用户存储。"""
        text = _read(SW_PATH)
        assert (
            re.search(r"caches\.keys\(\)", text)
            and re.search(r"aiia-static-", text)
            and re.search(r"caches\.delete\(", text)
        ), (
            "期望 ``activate`` 阶段调用 ``caches.keys()`` + 过滤 "
            "``aiia-static-*`` + ``caches.delete()`` 清理旧版本。"
        )

    def test_install_skip_waiting(self) -> None:
        """``install`` 阶段调用 ``skipWaiting()`` 让新 SW 立即接管。"""
        text = _read(SW_PATH)
        assert re.search(r"self\.skipWaiting\(\)", text), (
            "期望 ``install`` 阶段调用 ``self.skipWaiting()``，"
            "否则 SW 升级要等所有 client 关闭才生效，体验差。"
        )

    def test_activate_clients_claim(self) -> None:
        """``activate`` 阶段调用 ``self.clients.claim()`` 让 SW 立即控制
        所有未受控的 client（首次 install 时尤其重要）。"""
        text = _read(SW_PATH)
        assert re.search(r"self\.clients\.claim\(\)", text), (
            "期望 ``activate`` 阶段调用 ``self.clients.claim()``。"
        )


# ===========================================================================
# B. 既有的 notificationclick 路由保留
# ===========================================================================


class TestNotificationClickPreserved:
    """``notificationclick`` 既有逻辑须保留（SW 升级兼容）。"""

    def test_notification_click_listener_present(self) -> None:
        text = _read(SW_PATH)
        assert re.search(
            r"self\.addEventListener\(\s*['\"]notificationclick['\"]", text
        ), "须保留 ``notificationclick`` 监听，不得回归通知功能。"

    def test_notification_close_call(self) -> None:
        text = _read(SW_PATH)
        assert re.search(r"event\.notification\.close\(\)", text), (
            "``event.notification.close()`` 必须保留——通知点击后立刻关闭通知中心条目。"
        )

    def test_clients_match_all_with_uncontrolled(self) -> None:
        text = _read(SW_PATH)
        assert re.search(r"self\.clients\.matchAll\(", text) and re.search(
            r"includeUncontrolled\s*:\s*true", text
        ), (
            "``self.clients.matchAll({includeUncontrolled: true})`` 必须保留——"
            "通知点击需要找到所有 Web UI 标签页（包括尚未受 SW 控制的）。"
        )

    def test_clients_open_window(self) -> None:
        text = _read(SW_PATH)
        assert re.search(r"self\.clients\.openWindow", text), (
            "``self.clients.openWindow`` 必须保留——找不到现有窗口时新开一个。"
        )
