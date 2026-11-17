"""The notification self-test judges by the settings in the file, as the real senders do.

``POST /api/system/notifications/test`` answers one question: would a notification go out now, with
the settings in force? It read ``notification_manager.config`` as it stood in memory. Nothing but
the senders refreshes that copy from the file (``/api/notify-new-tasks`` and the MCP
server for every new task). In a Web UI process that has sent no notification since the file was
edited, the self-test therefore judged by the old settings: Bark switched on in the file was "no
provider enabled", Bark switched off in the file was dispatched. The route now refreshes first, like
the other routes that send. A refresh that fails leaves the settings in memory in force and does
not turn the self-test into an error.
"""

from __future__ import annotations

import os
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest

from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.notification_manager import NotificationManager
from ai_intervention_agent.notification_models import NotificationType

MODULE = "ai_intervention_agent.notification_manager"
ROUTE_MODULE = "ai_intervention_agent.web_ui_routes.notification"
URL = "/api/system/notifications/test"
FIRST_MTIME = 1_700_000_000.0


class World:
    """A settings file, a real ``ConfigManager`` on it (no watcher thread) and a notification manager."""

    def __init__(self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
        self._monkeypatch = monkeypatch
        self.path = tmp_path / "config.toml"
        self._mtime = FIRST_MTIME
        self.edit(enabled=True, bark_enabled=False, web_enabled=False)
        self.config = ConfigManager(str(self.path))
        self.manager = NotificationManager._create_test_instance()
        self.send = MagicMock(return_value="evt-r1108")
        monkeypatch.setattr(self.manager, "send_notification", self.send)
        monkeypatch.setattr(f"{MODULE}.get_config", lambda: self.config)
        monkeypatch.setattr(f"{MODULE}.CONFIG_FILE_AVAILABLE", True)
        self.manager.refresh_config_from_file()

    def edit(self, **settings: bool) -> None:
        """Write the ``[notification]`` table the way ``ConfigManager`` saves it, with a newer mtime."""
        text = "[notification]\n" + "".join(
            f"{key} = {str(value).lower()}\n" for key, value in settings.items()
        )
        new = self.path.with_name(self.path.name + ".new")
        new.write_text(text, encoding="utf-8")
        self._mtime += 10
        os.utime(new, (self._mtime, self._mtime))
        os.replace(new, self.path)

    def watcher_loads_the_file(self) -> None:
        self.config.reload()

    def replace_the_refresh(self, replacement: MagicMock) -> None:
        self._monkeypatch.setattr(self.manager, "refresh_config_from_file", replacement)


@pytest.fixture
def world(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> World:
    return World(tmp_path, monkeypatch)


@pytest.fixture(scope="module")
def client() -> Iterator[Any]:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="r1108 self-test", task_id="rt-r1108", port=19208)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    yield ui.app.test_client()


def post(client: Any, world: World, **body: Any) -> Any:
    with patch.multiple(
        ROUTE_MODULE,
        notification_manager=world.manager,
        NotificationType=NotificationType,
    ):
        return client.post(URL, json=body)


class TestTheFileDecides:
    def test_bark_switched_on_in_the_file_is_dispatched(
        self, client: Any, world: World
    ) -> None:
        world.edit(enabled=True, bark_enabled=True, web_enabled=False)
        world.watcher_loads_the_file()

        reply = post(client, world, provider="bark")

        body = reply.get_json()
        assert reply.status_code == 200
        assert body["success"] is True, body
        assert body["providers_dispatched"] == ["bark"]
        world.send.assert_called_once()
        assert world.send.call_args.kwargs["types"] == [NotificationType.BARK]

    def test_bark_switched_off_in_the_file_is_not_dispatched(
        self, client: Any, world: World
    ) -> None:
        world.edit(enabled=True, bark_enabled=True, web_enabled=False)
        world.watcher_loads_the_file()
        assert post(client, world, provider="bark").get_json()["success"] is True
        world.send.reset_mock()

        world.edit(enabled=True, bark_enabled=False, web_enabled=False)
        world.watcher_loads_the_file()
        body = post(client, world, provider="bark").get_json()

        assert body["success"] is False
        assert body["providers_dispatched"] == []
        world.send.assert_not_called()

    def test_the_whole_feature_switched_off_in_the_file_is_reported(
        self, client: Any, world: World
    ) -> None:
        world.edit(enabled=False, bark_enabled=True, web_enabled=True)
        world.watcher_loads_the_file()

        body = post(client, world).get_json()

        assert body["success"] is False
        assert "enabled=false" in body["message"]
        world.send.assert_not_called()

    def test_all_providers_follow_the_file(self, client: Any, world: World) -> None:
        world.edit(
            enabled=True,
            bark_enabled=True,
            web_enabled=True,
            sound_enabled=False,
            system_enabled=False,
        )
        world.watcher_loads_the_file()

        body = post(client, world, provider="all").get_json()

        assert body["success"] is True, body
        assert sorted(body["providers_dispatched"]) == sorted(["bark", "web"])


class TestTheRefresh:
    def test_it_is_asked_once_per_request(self, client: Any, world: World) -> None:
        spy = MagicMock(wraps=world.manager.refresh_config_from_file)
        world.replace_the_refresh(spy)
        world.edit(enabled=True, bark_enabled=True, web_enabled=False)
        world.watcher_loads_the_file()

        post(client, world, provider="bark")

        spy.assert_called_once_with()

    def test_a_bad_provider_is_refused_whether_or_not_the_file_is_read(
        self, client: Any, world: World
    ) -> None:
        reply = post(client, world, provider="weibo")

        assert reply.status_code == 400
        assert reply.get_json()["error"] == "invalid_provider"
        world.send.assert_not_called()

    def test_a_refresh_that_fails_leaves_the_settings_in_memory_in_force(
        self, client: Any, world: World
    ) -> None:
        world.edit(enabled=True, bark_enabled=True, web_enabled=False)
        world.watcher_loads_the_file()
        world.replace_the_refresh(MagicMock(side_effect=RuntimeError("disk gone")))

        reply = post(client, world, provider="bark")

        body = reply.get_json()
        assert reply.status_code == 200
        # nothing was refreshed: Bark is still off in memory, so nothing is dispatched
        assert body["success"] is False
        assert body["providers_dispatched"] == []
        world.send.assert_not_called()

    def test_without_the_notification_system_nothing_is_read(
        self, client: Any, world: World
    ) -> None:
        with patch.multiple(
            ROUTE_MODULE, notification_manager=None, NotificationType=NotificationType
        ):
            with patch(f"{ROUTE_MODULE}._ensure_notification_loaded"):
                reply = client.post(URL, json={})

        assert reply.status_code == 500
        assert reply.get_json()["error"] == "notification_unavailable"
