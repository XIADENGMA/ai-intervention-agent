"""What the recorders of the settings routes share.

The real `WebFeedbackUI` app runs under the Flask test client. Two things around its routes are
replaced, so that a case starts from a known state and the recorder can see what the route did:

- `get_config()` of `web_ui_routes.notification` returns a `FakeConfig`. It serves the default
  sections that the real `ConfigManager` returns, with the overrides of the case, and it keeps
  what `update_section` was given.
- `notification_manager` of the same module is a fresh `NotificationManager` with its own config.

The route, its coercions, the Pydantic rules of the manager and the texts of the answers are the
baseline. Importing this module points the baseline at a temp config file first.
"""

from __future__ import annotations

import copy
import json
import logging
from contextlib import ExitStack
from pathlib import Path
from typing import Any
from unittest import mock

from _notify import python_config, section_of

from ai_intervention_agent import web_ui
from ai_intervention_agent.config_manager import get_config as real_get_config
from ai_intervention_agent.notification_manager import NotificationManager
from ai_intervention_agent.web_ui_routes import notification as routes

logging.disable(logging.CRITICAL)

PORT = 8081
BASE_URL = f"http://127.0.0.1:{PORT}"
CONFIG_FILE = Path("/data/aiia/config.toml")

BASE_NOTIFICATION: dict[str, Any] = real_get_config().get_section("notification")
BASE_FEEDBACK: dict[str, Any] = real_get_config().get_section("feedback")


class FakeConfig:
    """The part of `ConfigManager` that the settings routes use."""

    def __init__(self, sections: dict[str, dict[str, Any]], invalid_file: bool = False):
        self.sections = copy.deepcopy(sections)
        self.on_disk_config_invalid = invalid_file
        self.config_file = CONFIG_FILE
        self.saved: dict[str, dict[str, Any]] = {}

    def get_section(self, name: str) -> dict[str, Any]:
        return copy.deepcopy(self.sections.get(name, {}))

    def update_section(self, name: str, values: dict[str, Any]) -> None:
        self.saved[name] = copy.deepcopy(values)
        self.sections[name] = copy.deepcopy(values)


_UI = web_ui.WebFeedbackUI(prompt="settings", task_id="settings", port=PORT)
_UI.app.config["TESTING"] = True
_UI.limiter.enabled = False
CLIENT = _UI.app.test_client()


def changed(before: dict[str, Any], after: dict[str, Any]) -> dict[str, Any]:
    """The keys of `after` that differ from `before`, in sorted order.

    Values are compared as JSON text, so that `1`, `1.0` and `true` differ, which `==` hides.
    """
    return {
        key: after[key]
        for key in sorted(after)
        if key not in before or json.dumps(before[key]) != json.dumps(after[key])
    }


def starting_section(
    base: dict[str, Any], overrides: dict[str, Any] | None
) -> dict[str, Any]:
    section = copy.deepcopy(base)
    section.update(copy.deepcopy(overrides or {}))
    return section


def post(path: str, body: Any, headers: dict[str, str] | None = None) -> Any:
    return CLIENT.post(
        path,
        data=json.dumps(body),
        content_type="application/json",
        headers=headers,
        base_url=BASE_URL,
    )


def get(path: str, headers: dict[str, str] | None = None) -> Any:
    return CLIENT.get(path, headers=headers, base_url=BASE_URL)


class Rig:
    """A fake config and a fresh manager, patched into the routes for the length of a `with`."""

    def __init__(
        self,
        sections: dict[str, dict[str, Any]],
        invalid_file: bool = False,
        manager: dict[str, Any] | None = None,
    ):
        self.config = FakeConfig(sections, invalid_file)
        self.manager = NotificationManager._create_test_instance()
        self.manager.config = python_config(manager or {})
        if self.manager.config.bark_enabled:
            self.manager._update_bark_provider()
        self.start = section_of(self.manager.config)
        self.manager_calls: list[dict[str, Any]] = []
        original = self.manager.update_config_without_save

        def spy(**kwargs: Any) -> None:
            self.manager_calls.append(copy.deepcopy(kwargs))
            original(**kwargs)

        self.manager.update_config_without_save = spy
        self._stack = ExitStack()

    def __enter__(self) -> Rig:
        self._stack.enter_context(
            mock.patch.object(routes, "get_config", lambda: self.config)
        )
        self._stack.enter_context(
            mock.patch.object(routes, "notification_manager", self.manager)
        )
        return self

    def __exit__(self, *exc: object) -> None:
        self._stack.close()
        for provider in list(self.manager._providers.values()):
            self.manager._safe_close_provider(provider)

    def manager_after(self) -> dict[str, Any]:
        return changed(self.start, section_of(self.manager.config))

    def providers(self) -> list[str]:
        return sorted(kind.value for kind in self.manager._providers)
