"""``GET /api/system/health`` stays open for monitors but does not describe this computer to strangers.

The token wall lets two health routes through without a token, because the MCP server and monitors
ask them before they have one. The system health answer also carried three fields about the computer
itself: the absolute path of ``config.toml`` (with the user name in it), the ``web_ui`` environment
overrides and the git commit of the build. A device on the network that was kept out of every other
route could still read them.

Now a visitor who is not on this computer and shows no API token gets ``null`` for those three
fields. ``status``, ``checks`` and the status code are the same for everybody, so a monitor loses
nothing it needs.
"""

from __future__ import annotations

from collections.abc import Generator, Iterator
from contextlib import contextmanager
from typing import Any, cast
from unittest.mock import patch

import pytest

from ai_intervention_agent.web_ui_routes import system as system_module
from tests.test_web_ui_token_wall import LAN, TOKEN, Wall, with_token

HEALTH = "/api/system/health"
DETAILS = ("config_file_path", "web_ui_env_overrides", "build")
STRANGER_VIA_PROXY = {"X-Forwarded-For": "192.168.10.99"}
PROXY_WITHOUT_VISITOR = {"X-Forwarded-Proto": "https"}


@contextmanager
def a_token_is_set() -> Generator[None]:
    """The system routes read the token from the configuration; nothing is written."""
    config_class = type(system_module.get_config())
    with (
        patch.object(
            config_class,
            "get_network_security_config",
            return_value={"api_token": "", "api_token_rotated_at": ""},
        ),
        patch.object(system_module, "_get_configured_api_token", return_value=TOKEN),
    ):
        yield


@pytest.fixture
def wall(monkeypatch: pytest.MonkeyPatch) -> Iterator[Wall]:
    with a_token_is_set():
        yield Wall(monkeypatch)


def details_of(response: Any) -> dict[str, object]:
    body = response.get_json()
    return {key: body[key] for key in DETAILS}


def everything_else(response: Any) -> dict[str, object]:
    body = response.get_json()
    return {
        "status": body["status"],
        "checks": sorted(body["checks"]),
        "version": body["version"],
        "has_uptime": body["uptime_seconds"] is not None,
    }


class TestWhoSeesTheDetails:
    @pytest.mark.parametrize("address", ["127.0.0.1", "::1"])
    def test_a_program_on_this_computer_sees_them(
        self, wall: Wall, address: str
    ) -> None:
        details = details_of(wall.call(HEALTH, address=address))

        assert isinstance(details["config_file_path"], str)
        assert isinstance(details["web_ui_env_overrides"], dict)
        assert isinstance(details["build"], dict)

    def test_another_device_without_the_token_does_not(self, wall: Wall) -> None:
        response = wall.call(HEALTH, address=LAN)

        assert response.status_code == 200
        assert details_of(response) == dict.fromkeys(DETAILS)

    @pytest.mark.parametrize(
        "headers",
        [
            {"Authorization": f"Bearer {TOKEN}"},
            with_token(),
        ],
        ids=["bearer", "x-api-token"],
    )
    def test_another_device_with_the_token_does(
        self, wall: Wall, headers: dict[str, str]
    ) -> None:
        details = details_of(wall.call(HEALTH, address=LAN, headers=headers))

        assert isinstance(details["config_file_path"], str)
        assert isinstance(details["web_ui_env_overrides"], dict)
        assert isinstance(details["build"], dict)

    def test_a_wrong_token_does_not_help(self, wall: Wall) -> None:
        response = wall.call(HEALTH, address=LAN, headers=with_token("x" * 24))

        assert response.status_code == 200
        assert details_of(response) == dict.fromkeys(DETAILS)

    def test_a_visitor_of_a_local_proxy_without_the_token_does_not(
        self, wall: Wall
    ) -> None:
        response = wall.call(HEALTH, address="127.0.0.1", headers=STRANGER_VIA_PROXY)

        assert details_of(response) == dict.fromkeys(DETAILS)

    def test_a_visitor_that_a_local_proxy_does_not_name_does_not(
        self, wall: Wall
    ) -> None:
        response = wall.call(HEALTH, address="127.0.0.1", headers=PROXY_WITHOUT_VISITOR)

        assert details_of(response) == dict.fromkeys(DETAILS)

    def test_a_visitor_of_a_local_proxy_with_the_token_does(self, wall: Wall) -> None:
        response = wall.call(
            HEALTH,
            address="127.0.0.1",
            headers={**STRANGER_VIA_PROXY, **with_token()},
        )

        assert isinstance(details_of(response)["config_file_path"], str)

    def test_a_web_ui_with_no_token_set_shows_them_to_this_computer_only(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        with patch.object(system_module, "_get_configured_api_token", return_value=""):
            wall = Wall(monkeypatch, token="")
            local = wall.call(HEALTH, address="127.0.0.1")
            stranger = wall.call(HEALTH, address=LAN)

        assert isinstance(details_of(local)["config_file_path"], str)
        assert details_of(stranger) == dict.fromkeys(DETAILS)

    def test_a_web_ui_on_loopback_shows_them_to_this_computer(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch, host="127.0.0.1")

        assert isinstance(
            details_of(wall.call(HEALTH, address="127.0.0.1"))["config_file_path"], str
        )


class TestMonitorsLoseNothing:
    def test_the_status_code_and_the_checks_are_the_same_for_everybody(
        self, wall: Wall
    ) -> None:
        inside = wall.call(HEALTH, address="127.0.0.1")
        outside = wall.call(HEALTH, address=LAN)

        assert inside.status_code == outside.status_code == 200
        assert everything_else(inside) == everything_else(outside)

    def test_the_route_stays_open_to_a_device_with_no_token(self, wall: Wall) -> None:
        # not a ``401``: monitors ask before they have a token
        assert wall.call(HEALTH, address=LAN).status_code == 200

    def test_the_other_routes_are_still_behind_the_wall(self, wall: Wall) -> None:
        assert wall.call("/api/system/api-token-info", address=LAN).status_code == 401

    def test_the_answer_has_every_field_for_everybody(self, wall: Wall) -> None:
        inside = wall.call(HEALTH, address="127.0.0.1").get_json()
        outside = wall.call(HEALTH, address=LAN).get_json()

        assert sorted(inside) == sorted(outside)


class TestNoPathReachesAStranger:
    def test_the_text_of_the_answer_holds_no_part_of_the_config_path(
        self, wall: Wall
    ) -> None:
        path = details_of(wall.call(HEALTH, address="127.0.0.1"))["config_file_path"]
        assert isinstance(path, str)

        body = wall.call(HEALTH, address=LAN).get_data(as_text=True)

        assert path not in body
        assert "config.toml" not in body

    def test_the_text_of_the_answer_holds_no_commit_for_a_stranger(
        self, wall: Wall
    ) -> None:
        build = details_of(wall.call(HEALTH, address="127.0.0.1"))["build"]
        assert isinstance(build, dict)
        commit = str(cast("dict[str, Any]", build).get("git_commit", ""))

        body = wall.call(HEALTH, address=LAN).get_data(as_text=True)

        assert "git_commit" not in body
        if commit and commit != "unknown":
            assert commit not in body
