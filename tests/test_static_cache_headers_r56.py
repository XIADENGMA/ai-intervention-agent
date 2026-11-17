"""静态资源 ``Cache-Control`` 与 conditional GET（ETag / 304）行为。

``add_security_headers`` hook 是 ``Cache-Control`` 权威；``/static/js/``、``/static/css/``、
``/static/locales/`` 策略一致。``send_from_directory`` 带 ``ETag``；``If-None-Match`` 命中返 304
无 body。长缓存头只给成功响应（错误响应 ``no-store``，见 ``test_static_errors_not_cached_r772``）。

断言只查 token（``86400``、``31536000``、``immutable``），不绑死整串 header。前缀用例可走
``process_response``，不必磁盘上真有文件。
"""

from __future__ import annotations

import unittest
from typing import Any


class _StaticHeaderTestBase(unittest.TestCase):
    _port: int = 19056
    _ui: Any = None
    _client: Any = None

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls._ui = WebFeedbackUI(
            prompt="r56-static-cache-test", task_id="r56-base", port=cls._port
        )
        cls._ui.app.config["TESTING"] = True
        cls._ui.limiter.enabled = False
        cls._client = cls._ui.app.test_client()


class TestHookSetsCacheControlForJsCss(_StaticHeaderTestBase):
    """``/static/js/`` / ``/static/css/``：hook 覆盖与 route 级 belt-and-
    suspenders 同值，最终响应必有 Cache-Control。"""

    def test_css_no_version_one_day(self) -> None:
        resp = self._client.get("/static/css/main.css")
        cache = resp.headers.get("Cache-Control", "")
        self.assertIn(
            "86400",
            cache,
            "无 ?v= 的 CSS 应被 hook（或 route）设为 1 day = 86400s",
        )
        resp.close()

    def test_css_with_version_one_year_immutable(self) -> None:
        resp = self._client.get("/static/css/main.css?v=abc")
        cache = resp.headers.get("Cache-Control", "")
        self.assertIn("31536000", cache)
        self.assertIn("immutable", cache)
        resp.close()

    def test_js_no_version_one_day(self) -> None:
        resp = self._client.get("/static/js/app.js")
        cache = resp.headers.get("Cache-Control", "")
        self.assertIn("86400", cache)
        resp.close()

    def test_js_with_version_one_year_immutable(self) -> None:
        resp = self._client.get("/static/js/app.js?v=abc")
        cache = resp.headers.get("Cache-Control", "")
        self.assertIn("31536000", cache)
        self.assertIn("immutable", cache)
        resp.close()


class TestHookCoversLocalesR56(_StaticHeaderTestBase):
    """``/static/locales/`` 与 js/css 同为 1 day（``?v=`` 时 1 year + immutable）。

    auto 语言模式下常拉 locale JSON；1 hour 缓存会频繁回源。
    """

    def test_locales_no_version_one_day(self) -> None:
        resp = self._client.get("/static/locales/zh-CN.json")
        cache = resp.headers.get("Cache-Control", "")
        self.assertIn(
            "86400",
            cache,
            "后无 ?v= 的 locales JSON 应被设为 1 day = 86400s",
        )
        resp.close()

    def test_locales_with_version_one_year_immutable(self) -> None:
        resp = self._client.get("/static/locales/zh-CN.json?v=abc")
        cache = resp.headers.get("Cache-Control", "")
        self.assertIn("31536000", cache)
        self.assertIn("immutable", cache)
        resp.close()

    def test_locales_non_json_returns_404(self) -> None:
        """白名单仍然只放行 ``.json``。"""
        resp = self._client.get("/static/locales/foo.txt")
        self.assertEqual(resp.status_code, 404)


class TestSpecialPathsKeepRouteLevelHeader(_StaticHeaderTestBase):
    """manifest、favicon、service worker 由 route 设 ``Cache-Control``（hook 不匹配前缀）。

    约定：manifest 1h、favicon 与 SW ``no-cache``。
    """

    def test_manifest_keeps_one_hour(self) -> None:
        resp = self._client.get("/manifest.webmanifest")
        if resp.status_code == 200:
            cache = resp.headers.get("Cache-Control", "")
            self.assertIn("3600", cache)
        resp.close()

    def test_favicon_keeps_no_cache(self) -> None:
        resp = self._client.get("/favicon.ico")
        if resp.status_code == 200:
            cache = resp.headers.get("Cache-Control", "")
            self.assertIn("no-cache", cache)
        resp.close()

    def test_service_worker_keeps_no_cache(self) -> None:
        resp = self._client.get("/notification-service-worker.js")
        if resp.status_code == 200:
            cache = resp.headers.get("Cache-Control", "")
            self.assertIn("no-cache", cache)
        resp.close()


class TestEtagAndConditionalGet(_StaticHeaderTestBase):
    """Flask ``send_from_directory`` 默认行为：自带 ``ETag``，``If-None-Match``
    命中时返回 304 Not Modified（无 body）。

    ``Cache-Control: max-age=86400`` 让浏览器在 1 天内不发请求；
    ``ETag + 304`` 让 1 天后发的请求不下载 body。
    两者互补。
    """

    def test_static_resource_returns_etag(self) -> None:
        resp = self._client.get("/static/css/main.css")
        if resp.status_code == 200:
            self.assertIsNotNone(
                resp.headers.get("ETag"),
                "static 资源必须自带 ETag 才能触发 conditional GET 304",
            )
        resp.close()

    def test_conditional_get_returns_304_when_etag_matches(self) -> None:
        """先发一次正常请求拿到 ETag，再带 ``If-None-Match`` 重发，
        预期 304 Not Modified。"""
        first = self._client.get("/static/css/main.css")
        if first.status_code != 200:
            first.close()
            self.skipTest("文件不存在，conditional GET 测试不适用")
        etag = first.headers.get("ETag")
        first.close()
        if not etag:
            self.skipTest("响应无 ETag，跳过")

        second = self._client.get(
            "/static/css/main.css", headers={"If-None-Match": etag}
        )
        try:
            self.assertEqual(
                second.status_code,
                304,
                "ETag 命中时应返回 304 Not Modified（无 body）",
            )
            self.assertEqual(
                second.data,
                b"",
                "304 响应必须 body 为空（这正是流量节省点）",
            )
        finally:
            second.close()


class TestHookCoversAllStaticPrefixes(_StaticHeaderTestBase):
    """各静态前缀经 hook 后 ``Cache-Control`` 符合预期。

    用 ``process_response`` 构造 200，只测路径与状态码，不依赖磁盘文件。
    """

    def _cache_control_for(self, path: str, status: int = 200) -> str:
        from flask import Response

        with self._ui.app.test_request_context(path):
            response = self._ui.app.process_response(Response("body", status=status))
        return response.headers.get("Cache-Control", "")

    def test_lottie_thirty_days_immutable(self) -> None:
        cache = self._cache_control_for("/static/lottie/anim.json")
        self.assertIn("2592000", cache)
        self.assertIn("immutable", cache)

    def test_fonts_thirty_days_immutable(self) -> None:
        cache = self._cache_control_for("/fonts/test.woff2")
        self.assertIn("2592000", cache)
        self.assertIn("immutable", cache)

    def test_sounds_one_week(self) -> None:
        cache = self._cache_control_for("/sounds/foo.mp3")
        self.assertIn("604800", cache)

    def test_icons_non_ico_one_week(self) -> None:
        cache = self._cache_control_for("/icons/icon.png")
        self.assertIn("604800", cache)

    def test_icons_ico_has_no_hook_policy(self) -> None:
        cache = self._cache_control_for("/icons/icon.ico")
        self.assertNotIn("max-age=604800", cache)


if __name__ == "__main__":
    unittest.main()
