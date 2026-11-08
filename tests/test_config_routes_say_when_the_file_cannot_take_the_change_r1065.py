"""R1065 — a config file that cannot be parsed no longer gets an "updated" and a "saved" for a change it cannot hold.

Why this exists
---------------
``config.toml`` is edited by hand, and a slip (``this is not valid toml`` on a line of its own) makes
it unparseable.  The running server copes (R783): the load fails, the memory keeps the last good
configuration, and every save is skipped so that the person's file is never overwritten with
defaults (``_save_config_immediate`` logs a WARNING and returns).  Changes made through the page or
the VS Code panel still work in the running process.

What nobody was told: ``POST /api/update-notification-config``, ``POST /api/update-feedback-config``
and ``POST /api/reset-feedback-config`` answered ``200 {"status": "success"}`` and the page said
"Feedback config saved".  The write is delayed (a background timer, three seconds), so the route
cannot see it fail; but it *can* see that the file is in the state in which every write is skipped.
After a restart the change was gone and nothing had said so but a line in a log.

Decision 51A (the person who owns the page): the three answers carry ``"persisted": false`` while
the file cannot be parsed, and the Web UI page and the VS Code panel say "applied, but not written
to the config file" instead of "saved".  (A change that cannot be written for another reason, a
read-only folder or a full disk, is only known to the background writer and is not handled.)

* ``ConfigManager.on_disk_config_invalid`` is the public form of the flag R783 keeps;
* the field is only ever sent as ``false``: a normal answer is exactly what it was, so nothing that
  reads the answer today can break; an answer in which nothing was changed (no field it knows, or a
  value it refuses with 400) does not carry it, as nothing was to be written;
* the request is still carried out in the running process (the notification manager and the
  feedback section take the new values), only the file is left alone.

Pattern: B (Flask test client) with a real ``ConfigManager`` on a throw-away file — the route and
the writer are the real ones; the notification manager is a stand-in so the process singleton is
left alone (as R790 does).
"""

from __future__ import annotations

import textwrap
import tomllib
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, patch

import pytest
import yaml
from flask.testing import FlaskClient

from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.server_config import PROMPT_SUFFIX_DEFAULT
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_notification_config_atomic_r790 import _manager

MODULE = "ai_intervention_agent.web_ui_routes.notification"

VALID = b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\n"
BROKEN = {
    "line-that-is-no-toml": (
        b"[web_ui]\nport = 18792\nthis is not valid toml\n\n[notification]\nsound_volume = 80\n"
    ),
    "same-key-twice": b"[web_ui]\nport = 18792\nport = 18793\n",
    "binary-garbage": bytes(range(256)) * 4,
}

# (url, body, section, key, what the key holds afterwards, what it is set to before)
CHANGES: dict[str, tuple[str, Any, str, str, Any, Any]] = {
    "notification": (
        "/api/update-notification-config",
        {"soundVolume": 30, "webIcon": "changed.png"},
        "notification",
        "web_icon",
        "changed.png",
        None,
    ),
    "feedback": (
        "/api/update-feedback-config",
        {"frontend_countdown": 123, "prompt_suffix": "changed suffix"},
        "feedback",
        "prompt_suffix",
        "changed suffix",
        None,
    ),
    # The reset puts the defaults back: something else is in the section when it comes.
    "feedback-reset": (
        "/api/reset-feedback-config",
        None,
        "feedback",
        "prompt_suffix",
        PROMPT_SUFFIX_DEFAULT,
        "something of the person's own",
    ),
}


@pytest.fixture(scope="module")
def client() -> FlaskClient:
    ui = WebFeedbackUI(
        prompt="r1065", task_id="r1065-task", auto_resubmit_timeout=0, port=19965
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


@pytest.fixture
def open_manager(tmp_path: Path) -> Iterator[Any]:
    """``open(content)`` -> a real manager on a file with that content; all are shut down."""
    managers: list[ConfigManager] = []

    def open_(content: bytes) -> tuple[ConfigManager, Path]:
        path = tmp_path / f"config-{len(managers)}.toml"
        path.write_bytes(content)
        manager = ConfigManager(str(path))
        managers.append(manager)
        return manager, path

    yield open_
    for manager in managers:
        manager.shutdown()


@contextmanager
def _routes_use(manager: ConfigManager) -> Iterator[None]:
    with (
        patch.multiple(
            MODULE, notification_manager=_manager(), NOTIFICATION_AVAILABLE=True
        ),
        patch(f"{MODULE}.get_config", return_value=manager),
    ):
        yield


def _post(client: FlaskClient, url: str, body: Any) -> Any:
    return client.post(url, json=body) if body is not None else client.post(url)


class TestTheFlagIsPublic:
    def test_a_good_file_is_not_invalid(self, open_manager: Any) -> None:
        manager, _ = open_manager(VALID)
        assert manager.on_disk_config_invalid is False

    @pytest.mark.parametrize("kind", sorted(BROKEN))
    def test_a_file_that_cannot_be_parsed_is(
        self, open_manager: Any, kind: str
    ) -> None:
        manager, _ = open_manager(BROKEN[kind])
        assert manager.on_disk_config_invalid is True

    def test_fixing_the_file_and_reloading_clears_it(self, open_manager: Any) -> None:
        manager, path = open_manager(BROKEN["line-that-is-no-toml"])
        manager.reload()
        assert manager.on_disk_config_invalid is True  # still broken: stays set
        path.write_bytes(VALID)
        manager.reload()
        assert manager.on_disk_config_invalid is False

    def test_a_missing_file_is_created_and_is_not_invalid(self, tmp_path: Path) -> None:
        manager = ConfigManager(str(tmp_path / "new" / "config.toml"))
        try:
            assert manager.on_disk_config_invalid is False
        finally:
            manager.shutdown()


@pytest.mark.parametrize("name", sorted(CHANGES))
class TestTheRoutesSayThatNothingWasWritten:
    @pytest.mark.parametrize("kind", sorted(BROKEN))
    def test_the_answer_carries_persisted_false(
        self, client: FlaskClient, open_manager: Any, name: str, kind: str
    ) -> None:
        url, body, *_ = CHANGES[name]
        manager, path = open_manager(BROKEN[kind])
        with _routes_use(manager):
            resp = _post(client, url, body)
        assert resp.status_code == 200, resp.get_data(as_text=True)
        payload = resp.get_json()
        assert payload["status"] == "success"
        assert payload["persisted"] is False
        assert payload["message"]

        # What a save does now: nothing, and the file is the person's own.
        before = path.read_bytes()
        manager.force_save()
        assert path.read_bytes() == before

    def test_the_change_is_carried_out_in_the_running_process(
        self, client: FlaskClient, open_manager: Any, name: str
    ) -> None:
        url, body, section, key, expected, before = CHANGES[name]
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        if before is not None:
            manager.update_section(section, {key: before})
            assert manager.get_section(section)[key] == before
        with _routes_use(manager):
            resp = _post(client, url, body)
        assert resp.status_code == 200
        assert manager.get_section(section)[key] == expected

    def test_control_a_good_file_gets_an_answer_without_the_field_and_the_change(
        self, client: FlaskClient, open_manager: Any, name: str
    ) -> None:
        url, body, section, key, expected, before = CHANGES[name]
        manager, path = open_manager(VALID)
        if before is not None:
            manager.update_section(section, {key: before})
        with _routes_use(manager):
            resp = _post(client, url, body)
        assert resp.status_code == 200, resp.get_data(as_text=True)
        payload = resp.get_json()
        assert payload["status"] == "success"
        assert "persisted" not in payload

        # The absence of the field is true: the change is in the file once the writer has run.
        manager.force_save()
        written = tomllib.loads(path.read_text(encoding="utf-8"))
        assert written[section][key] == expected

    def test_fixing_the_file_takes_the_field_away_again(
        self, client: FlaskClient, open_manager: Any, name: str
    ) -> None:
        url, body, *_ = CHANGES[name]
        manager, path = open_manager(BROKEN["line-that-is-no-toml"])
        path.write_bytes(VALID)
        manager.reload()
        with _routes_use(manager):
            resp = _post(client, url, body)
        assert resp.status_code == 200
        assert "persisted" not in resp.get_json()


class TestAnAnswerWithoutAChangeHasNothingToSay:
    @pytest.mark.parametrize(
        "url", ["/api/update-notification-config", "/api/update-feedback-config"]
    )
    def test_no_field_it_knows(
        self, client: FlaskClient, open_manager: Any, url: str
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        with _routes_use(manager):
            resp = client.post(url, json={"nothing": 1})
        assert resp.status_code == 200
        payload = resp.get_json()
        assert payload["status"] == "success"
        assert "persisted" not in payload

    @pytest.mark.parametrize(
        ("url", "body"),
        [
            ("/api/update-notification-config", {"enabled": None}),
            ("/api/update-feedback-config", {"frontend_countdown": "x"}),
        ],
    )
    def test_a_value_it_refuses(
        self, client: FlaskClient, open_manager: Any, url: str, body: Any
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        with _routes_use(manager):
            resp = client.post(url, json=body)
        assert resp.status_code == 400
        assert "persisted" not in resp.get_json()


def _note(manager: Any) -> dict[str, bool]:
    # Imported here: on the code before R1065 the helper does not exist, and only the tests that
    # are about it should fail then, not the whole file.
    from ai_intervention_agent.web_ui_routes._config_persistence import (
        persistence_note,
    )

    return persistence_note(manager)


class TestOnlyARealTrueCounts:
    """Tests swap the manager for a ``MagicMock``, whose every attribute is truthy: not a verdict."""

    def test_true_is_the_verdict(self) -> None:
        assert _note(SimpleNamespace(on_disk_config_invalid=True)) == {
            "persisted": False
        }

    @pytest.mark.parametrize("value", [False, None, 0, 1, "yes", MagicMock()])
    def test_nothing_else_is(self, value: Any) -> None:
        assert _note(SimpleNamespace(on_disk_config_invalid=value)) == {}

    def test_a_manager_that_does_not_know_the_flag(self) -> None:
        assert _note(object()) == {}

    def test_a_magicmock_manager(self) -> None:
        assert _note(MagicMock()) == {}


class TestTheLogTellsTheSameStory:
    def test_a_warning_instead_of_the_line_that_says_it_was_written(
        self, client: FlaskClient, open_manager: Any
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        # The route logger is an EnhancedLogger (no propagation to the root): look at its calls.
        with patch(f"{MODULE}.logger") as log, _routes_use(manager):
            client.post("/api/update-notification-config", json={"webIcon": "x.png"})
            client.post("/api/update-feedback-config", json={"prompt_suffix": "x"})
            client.post("/api/reset-feedback-config")
        warnings = [call.args[0] for call in log.warning.call_args_list]
        infos = [call.args[0] for call in log.info.call_args_list]
        assert any(
            "只在内存里更新了" in line and "通知配置" in line for line in warnings
        )
        assert any(
            "只在内存里更新了" in line and "反馈配置" in line for line in warnings
        )
        assert any("只在内存里重置了" in line for line in warnings)
        assert not any("已更新" in line or "已重置" in line for line in infos)

    def test_control_a_good_file_keeps_the_info_lines(
        self, client: FlaskClient, open_manager: Any
    ) -> None:
        manager, _ = open_manager(VALID)
        with patch(f"{MODULE}.logger") as log, _routes_use(manager):
            client.post("/api/update-notification-config", json={"webIcon": "x.png"})
            client.post("/api/update-feedback-config", json={"prompt_suffix": "x"})
            client.post("/api/reset-feedback-config")
        infos = [call.args[0] for call in log.info.call_args_list]
        assert any("通知配置已更新到配置文件和内存" in line for line in infos)
        assert any("反馈配置已更新" in line for line in infos)
        assert any("反馈配置已重置为默认值" in line for line in infos)
        assert not any(
            "只在内存里" in call.args[0] for call in log.warning.call_args_list
        )


class TestTheDocumentationOfTheRoutes:
    @pytest.mark.parametrize(
        "endpoint",
        [
            "update_notification_config",
            "update_feedback_config",
            "reset_feedback_config",
        ],
    )
    def test_the_swagger_text_describes_the_field(
        self, client: FlaskClient, endpoint: str
    ) -> None:
        view = client.application.view_functions[endpoint]
        doc = textwrap.dedent((view.__doc__ or "").split("---", 1)[1])
        spec = yaml.safe_load(doc)
        properties = spec["responses"][200]["schema"]["properties"]
        assert properties["persisted"]["type"] == "boolean"
        assert properties["persisted"]["enum"] == [False]
        assert properties["status"]["example"] == "success"
