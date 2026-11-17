"""Electron 宿主上系统通知经 ``showSystemNotification`` 的回退链。

SW ``showNotification`` 在 Electron webview 常 resolve 但不显示。
``isElectronHost()`` 时走页面级 ``Notification``；否则 SW 成功后
``getNotifications({tag})`` 验证，未显示则回退。查询异常时保守当作成功。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
NM_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-manager.js"
)


class TestElectronHostDetection(unittest.TestCase):
    src = NM_JS.read_text(encoding="utf-8")

    def test_detector_defined(self) -> None:
        self.assertIn("isElectronHost()", self.src)
        self.assertIn(r"/\bElectron\//i.test(navigator.userAgent)", self.src)

    def test_detector_fail_safe(self) -> None:
        """UA 读取异常时返回 false（按普通浏览器处理，不激进跳过 SW）。"""
        m = re.search(r"isElectronHost\(\)\s*\{([\s\S]*?)\n  \}", self.src)
        self.assertIsNotNone(m)
        assert m is not None
        self.assertIn("return false", m.group(1))


class TestShowSystemNotificationFallbackChain(unittest.TestCase):
    src = NM_JS.read_text(encoding="utf-8")

    def _body(self) -> str:
        m = re.search(
            r"async showSystemNotification\(title, notificationOptions, options = \{\}\)\s*\{"
            r"([\s\S]*?)\n  \}\n",
            self.src,
        )
        assert m is not None, "未找到 showSystemNotification"
        return m.group(1)

    def test_electron_skips_service_worker_path(self) -> None:
        body = self._body()
        self.assertIn("this.isElectronHost()", body)
        self.assertIn("skipServiceWorkerPath", body)
        # Electron 命中时 registration 必须为 null（跳过 SW 注册/展示）
        self.assertRegex(body, r"skipServiceWorkerPath\s*\?\s*null")

    def test_runtime_verification_via_get_notifications(self) -> None:
        """SW resolve 后必须回查 getNotifications({tag}) 验证真实显示。"""
        body = self._body()
        self.assertIn("getNotifications", body)
        self.assertIn("tag: notificationOptions.tag", body)

    def test_verification_failure_falls_back_to_page_notification(self) -> None:
        """回查为空 → 不 return，落到页面级 new Notification 路径。"""
        body = self._body()
        self.assertIn("silently dropped", body)
        # 页面级构造仍然存在（回退目的地）
        self.assertIn("new Notification(title, notificationOptions)", body)

    def test_verification_exception_treated_as_success(self) -> None:
        """getNotifications 本身异常 → displayed 保守置 true，
        防止 Android Chrome 等 SW-only 平台被误回退（页面级构造在
        Android 上会抛 TypeError）。"""
        body = self._body()
        self.assertRegex(
            body,
            r"catch \(_e\) \{\s*displayed = true",
        )


if __name__ == "__main__":
    unittest.main()
