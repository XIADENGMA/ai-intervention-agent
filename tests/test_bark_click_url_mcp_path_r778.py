"""MCP ``interactive_feedback`` must put ``base_url`` in Bark notification metadata so click URLs render.

Bark builds ``url`` from ``bark_url_template`` and ``metadata["base_url"]``.
``launch_feedback_ui`` resolves ``external_base_url`` into metadata; the MCP tool path used to
omit it, so ``{base_url}`` went empty and templates like ``{base_url}/?task_id=...`` were dropped.

``_dispatch_new_task_notification`` now resolves ``base_url`` like ``launch_feedback_ui``.
Loopback-only or failed resolution omits the link; the notification still sends.

Covers metadata with/without ``base_url``, resolution errors, real manager JSON ``url`` field,
and clearer WARNING when the template needs ``base_url`` but none is available.
"""

from __future__ import annotations

import asyncio
from concurrent.futures import ThreadPoolExecutor
from typing import Any
from unittest.mock import MagicMock, patch

import pytest

import ai_intervention_agent.server_feedback as server
from ai_intervention_agent.notification_manager import (
    NotificationEvent,
    NotificationManager,
)
from ai_intervention_agent.notification_models import NotificationType
from ai_intervention_agent.notification_providers import BarkNotificationProvider
from ai_intervention_agent.server_config import WebUIConfig
from tests.test_notification_off_event_loop_r776 import TASK_ID, _Harness
from tests.test_notification_providers import create_event

EXTERNAL = "http://192.168.1.50:18998"


def _run(harness: _Harness) -> list[Any]:
    async def main() -> list[Any]:
        return await harness.call()

    return asyncio.run(main())


def _metadata(harness: _Harness) -> dict[str, Any]:
    harness.notifier.send_notification.assert_called_once()
    return harness.notifier.send_notification.call_args.kwargs["metadata"]


class TestTheMetadataTheNotificationGets:
    def test_a_configured_external_base_url_is_passed_on(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        harness = _Harness(
            monkeypatch,
            WebUIConfig(host="127.0.0.1", port=18998, external_base_url=EXTERNAL),
        )

        _run(harness)

        assert _metadata(harness) == {
            "task_id": TASK_ID,
            "source": "interactive_feedback",
            "base_url": EXTERNAL,
        }

    def test_a_loopback_only_setup_passes_no_base_url(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        harness = _Harness(monkeypatch)

        _run(harness)

        assert _metadata(harness) == {
            "task_id": TASK_ID,
            "source": "interactive_feedback",
        }

    def test_a_failing_resolution_only_drops_the_link(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        harness = _Harness(
            monkeypatch,
            WebUIConfig(host="127.0.0.1", port=18998, external_base_url=EXTERNAL),
        )

        def broken(*_args: Any, **_kwargs: Any) -> str:
            raise RuntimeError("cannot resolve")

        monkeypatch.setattr(server.server_config, "resolve_external_base_url", broken)

        result = _run(harness)

        assert "the answer" in result[0].text
        assert _metadata(harness) == {
            "task_id": TASK_ID,
            "source": "interactive_feedback",
        }


def _real_manager() -> tuple[NotificationManager, MagicMock]:
    """真实的 manager 和 Bark 渠道；渠道的 HTTP session 换成记录器。"""
    manager = NotificationManager._create_test_instance()
    manager._executor = ThreadPoolExecutor(max_workers=3, thread_name_prefix="R778")
    manager.refresh_config_from_file = lambda force=False: None  # ty: ignore[invalid-assignment]
    manager.config.bark_enabled = True
    manager.config.bark_url = "https://bark.example.com/push"
    manager.config.bark_device_key = "ABCDEF1234567890abcdef"
    manager.config.bark_action = "url"
    manager.config.bark_timeout = 3
    manager.config.retry_count = 0
    provider = BarkNotificationProvider(manager.config)
    provider.session.close()
    session = MagicMock()
    session.post.return_value = MagicMock(status_code=200)
    provider.session = session
    manager.register_provider(NotificationType.BARK, provider)
    return manager, session


def _pushed(session: MagicMock) -> dict[str, Any]:
    session.post.assert_called_once()
    return session.post.call_args.kwargs["json"]


class TestWhatBarkReceives:
    def test_the_push_carries_the_click_link(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        harness = _Harness(
            monkeypatch,
            WebUIConfig(host="127.0.0.1", port=18998, external_base_url=EXTERNAL),
        )
        manager, session = _real_manager()
        monkeypatch.setattr(server, "notification_manager", manager)
        try:
            _run(harness)
        finally:
            manager.shutdown(wait=True)

        pushed = _pushed(session)
        assert pushed["url"] == f"{EXTERNAL}/?task_id={TASK_ID}"
        assert pushed["source"] == "interactive_feedback"

    def test_without_an_external_url_the_push_still_goes_out_without_a_link(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        harness = _Harness(monkeypatch)
        manager, session = _real_manager()
        monkeypatch.setattr(server, "notification_manager", manager)
        try:
            _run(harness)
        finally:
            manager.shutdown(wait=True)

        assert "url" not in _pushed(session)


def _bark_provider(template: str) -> tuple[BarkNotificationProvider, MagicMock]:
    manager = NotificationManager._create_test_instance()
    manager.config.bark_enabled = True
    manager.config.bark_url = "https://bark.example.com/push"
    manager.config.bark_device_key = "ABCDEF1234567890abcdef"
    manager.config.bark_action = "url"
    manager.config.bark_url_template = template
    provider = BarkNotificationProvider(manager.config)
    provider.session.close()
    session = MagicMock()
    session.post.return_value = MagicMock(status_code=200)
    provider.session = session
    return provider, session


def _event(**metadata: Any) -> NotificationEvent:
    return create_event(
        title="title", message="message", metadata={"task_id": TASK_ID, **metadata}
    )


class TestTheWarningForAnEmptyBaseUrl:
    def test_it_names_the_cause_and_the_setting(self) -> None:
        provider, session = _bark_provider("{base_url}/?task_id={task_id}")

        with patch(
            "ai_intervention_agent.notification_providers.logger.warning"
        ) as warning:
            assert provider.send(_event()) is True

        assert "url" not in _pushed(session)
        warning.assert_called_once()
        text = warning.call_args.args[0]
        assert "/?task_id=" in text
        assert "external_base_url" in text

    def test_a_template_without_a_base_url_placeholder_gets_no_such_hint(self) -> None:
        provider, session = _bark_provider("ai.local/?task_id={task_id}")

        with patch(
            "ai_intervention_agent.notification_providers.logger.warning"
        ) as warning:
            assert provider.send(_event()) is True

        assert "url" not in _pushed(session)
        warning.assert_called_once()
        assert "external_base_url" not in warning.call_args.args[0]

    def test_a_known_base_url_still_renders_the_link(self) -> None:
        provider, session = _bark_provider("{base_url}/?task_id={task_id}")

        assert provider.send(_event(base_url=EXTERNAL)) is True

        assert _pushed(session)["url"] == f"{EXTERNAL}/?task_id={TASK_ID}"
