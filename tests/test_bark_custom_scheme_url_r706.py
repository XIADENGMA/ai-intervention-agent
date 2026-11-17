"""Bark 通知点击 URL 须接受自定义 scheme（如 ``shortcuts://`` 深链）。

iOS Bark 的 ``url`` 字段支持任意 scheme。推荐
``shortcuts://run-shortcut?name=ai%20intervention%20agent``：点通知启动快捷指令
打开 Web UI。

旧代码要求渲染结果以 ``http://`` 或 ``https://`` 开头，``shortcuts://``
模板被丢弃并 warn，推荐用法不可用。

契约：

1. 模板路径：``_is_acceptable_bark_click_url`` 接受合法 ``scheme://``
   （RFC 3986 §3.1，须含 ``://``）；``javascript:`` / ``data:`` 等无 authority 形态拒绝。
2. metadata 路径：显式候选 URL 同样校验；非法则跳过并由模板兜底。
3. loopback 抑制只对 http(s)：``shortcuts://localhost`` 是 App 深链，不做 host 解析；
   ``http://localhost:8080`` 抑制行为不变。
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path
from unittest.mock import MagicMock

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.notification_models import (
    NotificationEvent,
    NotificationTrigger,
    NotificationType,
)
from ai_intervention_agent.notification_providers import (
    BarkNotificationProvider,
    _bark_url_is_loopback,
    _is_acceptable_bark_click_url,
)

SHORTCUTS_URL = "shortcuts://run-shortcut?name=ai%20intervention%20agent"


def _make_bark_config(
    *,
    bark_action: str = "url",
    bark_url_template: str = "{base_url}/?task_id={task_id}",
) -> MagicMock:
    cfg = MagicMock()
    cfg.bark_url = "https://api.day.app/push"
    cfg.bark_device_key = "device-key-stub"
    cfg.bark_icon = ""
    cfg.bark_action = bark_action
    cfg.bark_url_template = bark_url_template
    cfg.bark_timeout = 10
    return cfg


def _make_event(event_id: str, metadata: dict) -> NotificationEvent:
    return NotificationEvent(
        id=event_id,
        title="t",
        message="m",
        trigger=NotificationTrigger.IMMEDIATE,
        types=[NotificationType.BARK],
        metadata=metadata,
    )


def _send_and_capture_body(
    provider: BarkNotificationProvider, event: NotificationEvent
) -> dict:
    provider.session = MagicMock()
    provider.session.post.return_value = MagicMock(
        status_code=200, json=MagicMock(return_value={"code": 200})
    )
    assert provider.send(event) is True
    return provider.session.post.call_args.kwargs["json"]


class TestAcceptableClickUrlHelper(unittest.TestCase):
    """``_is_acceptable_bark_click_url`` 接受合法 ``scheme://``。"""

    def test_http_and_https_accepted(self) -> None:
        self.assertTrue(_is_acceptable_bark_click_url("http://ai.local:8081/"))
        self.assertTrue(_is_acceptable_bark_click_url("https://example.com/x"))

    def test_custom_schemes_accepted(self) -> None:
        self.assertTrue(_is_acceptable_bark_click_url(SHORTCUTS_URL))
        self.assertTrue(_is_acceptable_bark_click_url("bark://x"))
        self.assertTrue(_is_acceptable_bark_click_url("my-app+v2://open/page"))

    def test_no_authority_schemes_rejected(self) -> None:
        # javascript: / data: / mailto: 没有 ``://``，天然拒绝
        self.assertFalse(_is_acceptable_bark_click_url("javascript:alert(1)"))
        self.assertFalse(_is_acceptable_bark_click_url("data:text/html,hi"))
        self.assertFalse(_is_acceptable_bark_click_url("mailto:a@b.c"))

    def test_garbage_rejected(self) -> None:
        self.assertFalse(_is_acceptable_bark_click_url(""))
        self.assertFalse(_is_acceptable_bark_click_url("not-a-url"))
        self.assertFalse(_is_acceptable_bark_click_url("://no-scheme"))
        self.assertFalse(_is_acceptable_bark_click_url("1abc://digit-first"))
        self.assertFalse(_is_acceptable_bark_click_url("scheme:// space"))


class TestLoopbackOnlyAppliesToHttp(unittest.TestCase):
    """loopback 抑制仅对 http(s)；自定义 scheme 不解析 host。"""

    def test_http_loopback_still_detected(self) -> None:
        self.assertTrue(_bark_url_is_loopback("http://localhost:8080"))
        self.assertTrue(_bark_url_is_loopback("http://127.0.0.1:8080/x"))

    def test_custom_scheme_never_loopback(self) -> None:
        self.assertFalse(_bark_url_is_loopback(SHORTCUTS_URL))
        # 奇异值：shortcuts://localhost 是 App 深链的 path 部分语义，
        # 不涉及网络解析，不得误杀
        self.assertFalse(_bark_url_is_loopback("shortcuts://localhost"))


class TestTemplateRendersCustomScheme(unittest.TestCase):
    """``shortcuts://`` 模板渲染结果须写入 Bark payload。"""

    def test_static_shortcuts_template_sent_as_url(self) -> None:
        provider = BarkNotificationProvider(
            _make_bark_config(bark_url_template=SHORTCUTS_URL)
        )
        body = _send_and_capture_body(
            provider,
            _make_event("evt-shortcuts", {"task_id": "abc"}),
        )
        self.assertEqual(body.get("url"), SHORTCUTS_URL)

    def test_custom_scheme_template_with_placeholder(self) -> None:
        provider = BarkNotificationProvider(
            _make_bark_config(bark_url_template="myapp://task/{task_id}")
        )
        body = _send_and_capture_body(
            provider,
            _make_event("evt-placeholder", {"task_id": "t-42"}),
        )
        self.assertEqual(body.get("url"), "myapp://task/t-42")

    def test_http_template_behavior_unchanged(self) -> None:
        provider = BarkNotificationProvider(_make_bark_config())
        body = _send_and_capture_body(
            provider,
            _make_event(
                "evt-http",
                {"base_url": "http://192.168.1.42:8080", "task_id": "x1"},
            ),
        )
        self.assertEqual(body.get("url"), "http://192.168.1.42:8080/?task_id=x1")

    def test_http_loopback_template_still_suppressed(self) -> None:
        provider = BarkNotificationProvider(_make_bark_config())
        body = _send_and_capture_body(
            provider,
            _make_event(
                "evt-loopback",
                {"base_url": "http://localhost:8080", "task_id": "x2"},
            ),
        )
        self.assertNotIn("url", body)

    def test_no_authority_template_rejected(self) -> None:
        provider = BarkNotificationProvider(
            _make_bark_config(bark_url_template="javascript:alert(1)")
        )
        body = _send_and_capture_body(
            provider,
            _make_event("evt-js", {"task_id": "x3"}),
        )
        self.assertNotIn("url", body)


class TestMetadataCustomSchemePassthrough(unittest.TestCase):
    """metadata 候选 URL 合法则透传，非法则跳过并由模板兜底。"""

    def test_metadata_shortcuts_url_passthrough(self) -> None:
        provider = BarkNotificationProvider(_make_bark_config())
        body = _send_and_capture_body(
            provider,
            _make_event("evt-meta-shortcuts", {"url": SHORTCUTS_URL}),
        )
        self.assertEqual(body.get("url"), SHORTCUTS_URL)

    def test_metadata_garbage_skipped_falls_back_to_template(self) -> None:
        provider = BarkNotificationProvider(_make_bark_config())
        body = _send_and_capture_body(
            provider,
            _make_event(
                "evt-meta-garbage",
                {
                    "url": "not a url at all",
                    "base_url": "http://192.168.1.42:8080",
                    "task_id": "y1",
                },
            ),
        )
        self.assertEqual(body.get("url"), "http://192.168.1.42:8080/?task_id=y1")


if __name__ == "__main__":
    unittest.main()
