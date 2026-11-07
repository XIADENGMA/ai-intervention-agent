"""R1004: saving a JSON config keeps its ``network_security`` section.

The in-memory config never holds ``network_security``: the section is read from the file when it
is needed and validated there, so that a mistake in it cannot leak into the other settings.  A TOML
save writes the in-memory config into the text it last read, so the section is carried along as it
was.  The JSON save wrote ``json.dumps(self._config)``, so every ordinary save of a JSON config file
(a setting changed on the page, a language switch, the save at exit) removed the section: the API
token, the allowed networks, the blocked addresses and the access-control switch.  The next read
found no section and fell back to the defaults (loopback only, no token), so remote access stopped
working while the page still showed the settings that had just been saved.

The JSON save now carries the section over from the text this process last read or wrote, as it
was written and where it was; a file without the section does not get one.
"""

from __future__ import annotations

import json
import shutil
import tomllib
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest

from ai_intervention_agent.config_manager import ConfigManager

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "config.toml.default"

USER_RULES = {
    "bind_interface": "0.0.0.0",
    "allowed_networks": ["127.0.0.0/8", "10.0.0.0/8"],
    "blocked_ips": ["10.0.0.9"],
    "access_control_enabled": True,
    "api_token": "tok-r1004-0123456789abcdef",
}

JSON_CONFIG = {
    "notification": {"bark_url": "https://A"},
    "network_security": USER_RULES,
    "web_ui": {"language": "en"},
}


def open_manager(path: Path) -> ConfigManager:
    manager = ConfigManager(str(path))
    manager.stop_file_watcher()
    manager._save_delay = 600.0
    return manager


@pytest.fixture
def make_manager(tmp_path: Path) -> Iterator[Callable[..., ConfigManager]]:
    opened: list[ConfigManager] = []

    def make(data: dict | None = None, name: str = "config.json") -> ConfigManager:
        path = tmp_path / name
        path.write_text(
            json.dumps(JSON_CONFIG if data is None else data), encoding="utf-8"
        )
        manager = open_manager(path)
        opened.append(manager)
        return manager

    yield make
    for manager in opened:
        with manager._lock:
            if manager._save_timer is not None:
                manager._save_timer.cancel()
                manager._save_timer = None


def plain_save(manager: ConfigManager) -> dict:
    manager.update_section("feedback", {"frontend_countdown": 123})
    manager.force_save()
    return json.loads(manager.config_file.read_text(encoding="utf-8"))


class TestAPlainSaveOfAJsonFile:
    def test_keeps_the_section(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        saved = plain_save(make_manager())

        assert saved["network_security"] == USER_RULES
        assert saved["feedback"]["frontend_countdown"] == 123

    def test_keeps_it_where_it_was(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        saved = plain_save(make_manager())

        assert list(saved)[:3] == ["notification", "network_security", "web_ui"]

    def test_keeps_it_as_it_was_written(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        written = {**USER_RULES, "allowed_networks": ["10.0.0.0/8", "not-a-network"]}
        manager = make_manager({**JSON_CONFIG, "network_security": written})

        saved = plain_save(manager)

        assert saved["network_security"] == written, (
            "the file keeps what the user wrote; the validation happens when it is read"
        )

    def test_leaves_the_user_rules_in_force(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        plain_save(manager)

        again = open_manager(manager.config_file)
        rules = again.get_network_security_config()

        assert rules["api_token"] == USER_RULES["api_token"]
        assert rules["allowed_networks"] == USER_RULES["allowed_networks"]
        assert rules["blocked_ips"] == USER_RULES["blocked_ips"]
        assert rules["access_control_enabled"] is True

    def test_keeps_a_change_made_through_the_network_security_save(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        manager.update_network_security_config({"blocked_ips": ["10.0.0.7"]})

        saved = plain_save(manager)

        assert saved["network_security"]["blocked_ips"] == ["10.0.0.7"]
        assert saved["network_security"]["api_token"] == USER_RULES["api_token"]

    def test_an_exit_without_changes_keeps_it_too(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()

        manager.shutdown()

        saved = json.loads(manager.config_file.read_text(encoding="utf-8"))
        assert saved["network_security"] == USER_RULES

    def test_does_not_add_a_section_the_file_did_not_have(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager({"notification": {"bark_url": "https://A"}})

        saved = plain_save(manager)

        assert "network_security" not in saved


def test_a_toml_file_keeps_it_too(tmp_path: Path) -> None:
    path = tmp_path / "config.toml"
    shutil.copyfile(TEMPLATE, path)
    manager = open_manager(path)
    before = tomllib.loads(path.read_text(encoding="utf-8"))["network_security"]

    manager.update_section("feedback", {"frontend_countdown": 123})
    manager.force_save()

    saved = tomllib.loads(path.read_text(encoding="utf-8"))
    assert saved["network_security"] == before
    assert saved["feedback"]["frontend_countdown"] == 123
