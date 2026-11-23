"""Saving one setting must leave the other settings in config.toml exactly as the person wrote them.

Found in a real run: ``curl -X POST .../api/system/rotate-api-token`` is the documented first step
for a phone. It writes two keys. The writer also wrote ``allowed_networks`` again, from plain data.
The list that the person had on six lines, with a comment after each address, came out on one line
without the comments. Every save of a section does this to every list in the section.

The writer now skips a key whose value did not change.
"""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import Any

import pytest

from ai_intervention_agent.config_manager import ConfigManager

TOKEN = "0123456789abcdef0123456789abcdef"
ROTATED_AT = "2026-11-23T10:20:42.270933Z"

NETWORK_LIST = (
    "allowed_networks = [\n"
    '    "127.0.0.0/8",    # Loopback / 本地回环\n'
    '    "::1/128",        # IPv6 loopback / IPv6 本地回环\n'
    '    "192.168.0.0/16", # Private / 私有网络\n'
    '    "10.0.0.0/8",     # Private / 私有网络\n'
    '    "172.16.0.0/12",  # Private / 私有网络\n'
    "]\n"
)

FILE = (
    "# my notes about this file\n"
    "[web_ui]\n"
    'host = "0.0.0.0"   # reachable from the phone\n'
    "port = 18793\n"
    "\n"
    "[network_security]\n"
    'bind_interface = "0.0.0.0"\n' + NETWORK_LIST + "# IP blacklist\n"
    "blocked_ips = []\n"
    'api_token = ""\n'
    'api_token_rotated_at = ""\n'
    "\n"
    "[feedback]\n"
    "frontend_countdown = 230\n"
    "resubmit_prompt = 'keep going, it said \"fixed\" but it was not'\n"
    "skill_dirs = [\n"
    '    "auto",  # let the program choose\n'
    "]\n"
    "\n"
    "[notification]\n"
    "enabled = true\n"
    "retry_count = 3  # after a failed push\n"
)


def put(tmp_path: Path, text: str = FILE) -> Path:
    path = tmp_path / "config.toml"
    path.write_text(text, encoding="utf-8")
    return path


def assert_lines_kept(saved: str, original: str, *changed_keys: str) -> None:
    """Every line of ``original`` is still in ``saved``, in the same order.

    The writer may add keys that the file did not have yet (it fills in the defaults), so the saved
    file can be longer. The lines of the keys in ``changed_keys`` are allowed to differ.
    """
    wanted = [
        line
        for line in original.splitlines()
        if not any(line.startswith(f"{key} =") for key in changed_keys)
    ]
    rest = iter(saved.splitlines())
    for line in wanted:
        assert any(line == candidate for candidate in rest), (
            f"this line of the original file is gone or changed: {line!r}"
        )


class TestRotatingTheTokenLeavesTheRestAlone:
    def test_the_list_with_comments_stays_on_its_lines(self, tmp_path: Path) -> None:
        path = put(tmp_path)

        ConfigManager(str(path)).update_network_security_config(
            {"api_token": TOKEN, "api_token_rotated_at": ROTATED_AT}
        )

        assert NETWORK_LIST in path.read_text(encoding="utf-8")

    def test_only_the_two_keys_that_changed_are_different(self, tmp_path: Path) -> None:
        path = put(tmp_path)

        ConfigManager(str(path)).update_network_security_config(
            {"api_token": TOKEN, "api_token_rotated_at": ROTATED_AT}
        )

        saved = path.read_text(encoding="utf-8")
        assert_lines_kept(saved, FILE, "api_token", "api_token_rotated_at")
        data = tomllib.loads(saved)
        assert data["network_security"]["api_token"] == TOKEN
        assert data["network_security"]["api_token_rotated_at"] == ROTATED_AT

    def test_the_token_keeps_working_after_the_write(self, tmp_path: Path) -> None:
        path = put(tmp_path)

        ConfigManager(str(path)).update_network_security_config(
            {"api_token": TOKEN, "api_token_rotated_at": ROTATED_AT}
        )

        settings = ConfigManager(str(path)).get_network_security_config()
        assert settings["api_token"] == TOKEN
        assert "192.168.0.0/16" in settings["allowed_networks"]


class TestSavingASectionLeavesItsOtherKeysAlone:
    def test_a_changed_setting_does_not_rewrite_the_lists_and_strings_next_to_it(
        self, tmp_path: Path
    ) -> None:
        path = put(tmp_path)
        manager = ConfigManager(str(path))

        manager.update_section("feedback", {"frontend_countdown": 200})
        manager.update_section("notification", {"retry_count": 5})
        manager.force_save()

        saved = path.read_text(encoding="utf-8")
        assert_lines_kept(saved, FILE, "frontend_countdown", "retry_count")
        data = tomllib.loads(saved)
        assert data["feedback"]["frontend_countdown"] == 200
        assert data["notification"]["retry_count"] == 5

    def test_the_comment_after_a_changed_value_survives(self, tmp_path: Path) -> None:
        path = put(tmp_path)
        manager = ConfigManager(str(path))

        manager.update_section("notification", {"retry_count": 5})
        manager.force_save()

        assert "retry_count = 5  # after a failed push" in path.read_text(
            encoding="utf-8"
        )


class TestAValueThatChangesIsStillWritten:
    def test_a_new_list_replaces_the_old_one(self, tmp_path: Path) -> None:
        path = put(tmp_path)

        ConfigManager(str(path)).update_network_security_config(
            {"allowed_networks": ["127.0.0.0/8", "192.168.10.0/24"]}
        )

        data = tomllib.loads(path.read_text(encoding="utf-8"))
        assert data["network_security"]["allowed_networks"] == [
            "127.0.0.0/8",
            "192.168.10.0/24",
        ]

    def test_a_list_with_one_address_more_is_written(self, tmp_path: Path) -> None:
        path = put(tmp_path)

        ConfigManager(str(path)).update_network_security_config(
            {
                "allowed_networks": [
                    "127.0.0.0/8",
                    "::1/128",
                    "192.168.0.0/16",
                    "10.0.0.0/8",
                    "172.16.0.0/12",
                    "100.64.0.0/10",
                ]
            }
        )

        data = tomllib.loads(path.read_text(encoding="utf-8"))
        assert "100.64.0.0/10" in data["network_security"]["allowed_networks"]


class TestTheComparison:
    @pytest.mark.parametrize(
        ("left", "right", "same"),
        [
            ("a", "a", True),
            ("a", "b", False),
            (2, 2, True),
            (2, 2.0, False),
            (True, 1, False),
            (False, 0, False),
            (["a", "b"], ["a", "b"], True),
            (["a", "b"], ["b", "a"], False),
            (["a"], ["a", "b"], False),
            (["a", "b"], ("a", "b"), True),
            ({"x": 1, "y": [1, 2]}, {"y": [1, 2], "x": 1}, True),
            ({"x": 1}, {"x": 1.0}, False),
            ([], [], True),
            ("", [], False),
        ],
    )
    def test_data_is_identical_only_when_value_and_type_match(
        self, left: Any, right: Any, same: bool
    ) -> None:
        from ai_intervention_agent.config_modules.toml_engine import (
            _identical_toml_data,
        )

        assert _identical_toml_data(left, right) is same

    def test_a_value_without_toml_data_behind_it_is_not_already_said(self) -> None:
        from ai_intervention_agent.config_modules.toml_engine import _file_already_says

        assert _file_already_says("plain text without unwrap", "x") is False
