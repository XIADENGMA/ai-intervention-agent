"""A browser on the computer that runs the Web UI needs no token, also by the computer's own address.

``http://ai.local:8081`` and ``http://<LAN address>:8081`` are the addresses that a person on this
computer types when ``localhost`` is not what the bookmark says. The kernel reports the address of
the network card as the source of that request, so the Web UI used to see "another device" and
asked the person who owns the computer for a token. A Web UI that listens on every address now
counts an address of this computer's network cards as this computer.

These tests pin what the rule allows and what it keeps out:

* the cards are read for each request, and a card list that cannot be read lets nobody in;
* a Web UI that listens on one address keeps the strict reading;
* a request that a reverse proxy passed on is a visitor of that proxy, whatever address it comes from;
* the routes that start programs or change the log level still need the loopback address or the token.

The wall is tested in ``test_web_ui_token_wall`` with the address of a computer that has no cards.
The real sockets are in ``test_web_ui_token_wall_over_sockets``.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

import pytest
from flask import g

from ai_intervention_agent import web_ui_security
from ai_intervention_agent import web_ui_validators as validators
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_auth import (
    FORWARDING_HEADER_PREFIX,
    FORWARDING_HEADERS,
    carries_forwarding_headers,
)
from ai_intervention_agent.web_ui_routes import auth as auth_routes
from ai_intervention_agent.web_ui_security import is_network_card_address
from tests.test_web_ui_token_wall import LAN, OTHER_LAN, TOKEN, Wall, with_token

# The cards of this computer in these tests, spelled as the ``Host`` values that
# ``this_computer_hosts`` gives. ``LAN`` and ``OTHER_LAN`` are other devices.
HOME = "192.168.10.5"
HOME_V6 = "2001:db8::5"
LINK_LOCAL = "fe80::1c2d:3e4f:5a6b:7c8d"
BRIDGE = "172.19.0.1"
CARDS = [HOME, f"[{HOME_V6}]", f"[{LINK_LOCAL}]", BRIDGE]
EVERYONE = {"allowed_networks": ["0.0.0.0/0", "::/0"]}


class Cards:
    """A stand-in for ``this_computer_hosts`` that counts the questions and can change its answer."""

    def __init__(self, monkeypatch: pytest.MonkeyPatch, cards: list[str]) -> None:
        self.cards = cards
        self.asked = 0
        monkeypatch.setattr(web_ui_security, "this_computer_hosts", self)

    def __call__(self) -> list[str]:
        self.asked += 1
        return list(self.cards)


@pytest.fixture
def cards(monkeypatch: pytest.MonkeyPatch) -> Cards:
    return Cards(monkeypatch, list(CARDS))


def open_to_every_network(wall: Wall) -> Wall:
    """The default ``allowed_networks`` lets private IPv4 networks in. These tests use IPv6 too."""
    wall.ui.network_security_config = validators.validate_network_security_config(
        EVERYONE
    )
    return wall


@pytest.fixture
def wall(monkeypatch: pytest.MonkeyPatch, cards: Cards) -> Wall:
    return open_to_every_network(Wall(monkeypatch))


class TestAnAddressOfThisComputerIsThisComputer:
    @pytest.mark.parametrize(
        "address",
        [
            HOME,
            BRIDGE,
            HOME_V6,
            HOME_V6.upper(),
            LINK_LOCAL,
            f"::ffff:{HOME}",
            f"::FFFF:{HOME}",
        ],
    )
    def test_the_address_of_a_network_card_needs_no_token(
        self, wall: Wall, address: str
    ) -> None:
        response = wall.call("/api/tasks", address=address)

        assert response.status_code == 200

    def test_another_device_in_the_same_network_still_needs_one(
        self, wall: Wall
    ) -> None:
        for address in (LAN, OTHER_LAN, "192.168.10.50", "2001:db8::6"):
            response = wall.call("/api/tasks", address=address)

            assert response.status_code == 401, address
            assert response.get_json()["error"] == "token_required"

    def test_the_main_page_opens_without_the_sign_in_page(self, wall: Wall) -> None:
        response = wall.call("/", address=HOME)

        assert response.status_code == 200
        assert b'id="sign-in-form"' not in response.data

    def test_a_computer_without_any_token_set_lets_itself_in(
        self, monkeypatch: pytest.MonkeyPatch, cards: Cards
    ) -> None:
        wall = open_to_every_network(Wall(monkeypatch, token=""))

        own = wall.call("/api/tasks", address=HOME)
        other = wall.call("/api/tasks", address=LAN)

        assert own.status_code == 200
        assert other.status_code == 401
        assert other.get_json()["error"] == "token_not_configured"

    def test_a_web_ui_on_the_ipv6_wildcard_counts_the_cards_too(
        self, monkeypatch: pytest.MonkeyPatch, cards: Cards
    ) -> None:
        wall = open_to_every_network(Wall(monkeypatch, host="::"))

        assert wall.call("/api/tasks", address=HOME).status_code == 200
        assert wall.call("/api/tasks", address=LAN).status_code == 401

    def test_the_token_still_works_for_another_device(self, wall: Wall) -> None:
        response = wall.call("/api/tasks", address=LAN, headers=with_token())

        assert response.status_code == 200

    def test_a_wrong_token_from_this_computer_costs_nothing(self, wall: Wall) -> None:
        for _ in range(30):
            wall.call("/api/tasks", address=HOME, headers=with_token("x" * 20))

        assert wall.call("/api/tasks", address=HOME).status_code == 200


class TestTheCardsAreReadForEachRequest:
    def test_an_address_that_the_computer_gave_up_is_not_this_computer_any_more(
        self, wall: Wall, cards: Cards
    ) -> None:
        assert wall.call("/api/tasks", address=HOME).status_code == 200

        cards.cards = ["10.1.2.3"]

        assert wall.call("/api/tasks", address=HOME).status_code == 401

    def test_an_address_that_the_computer_just_got_counts_at_once(
        self, wall: Wall, cards: Cards
    ) -> None:
        cards.cards = []
        assert wall.call("/api/tasks", address="10.1.2.3").status_code == 401

        cards.cards = ["10.1.2.3"]

        assert wall.call("/api/tasks", address="10.1.2.3").status_code == 200

    def test_cards_that_cannot_be_read_let_nobody_in(
        self, wall: Wall, cards: Cards
    ) -> None:
        cards.cards = []

        for address in (HOME, LAN):
            assert wall.call("/api/tasks", address=address).status_code == 401, address

    def test_a_client_address_that_is_not_an_address_is_stopped_before_the_wall(
        self, wall: Wall, cards: Cards
    ) -> None:
        """The access control refuses it first, so the cards are not even read."""
        for address in ("", "not an address"):
            assert wall.call("/api/tasks", address=address).status_code == 403, address

        assert cards.asked == 0

    def test_a_request_from_loopback_never_reads_the_cards(
        self, wall: Wall, cards: Cards
    ) -> None:
        for address in ("127.0.0.1", "::1", "::ffff:127.0.0.1"):
            wall.call("/api/tasks", address=address)

        assert cards.asked == 0

    def test_a_file_of_the_page_never_reads_the_cards(
        self, wall: Wall, cards: Cards
    ) -> None:
        wall.call("/api/health", address=LAN)
        wall.call("/static/css/main.css", address=LAN)

        assert cards.asked == 0

    def test_a_request_from_another_address_reads_them_once(
        self, wall: Wall, cards: Cards
    ) -> None:
        wall.call("/api/tasks", address=LAN)

        assert cards.asked == 1

    def test_a_computer_whose_cards_cannot_be_read_lets_nobody_in(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """``this_computer_hosts`` itself, with a ``psutil`` that fails."""

        def refuse() -> Any:
            raise OSError("no cards today")

        monkeypatch.setattr("psutil.net_if_addrs", refuse)
        wall = open_to_every_network(Wall(monkeypatch))

        assert wall.call("/api/tasks", address=HOME).status_code == 401
        assert wall.call("/api/tasks", address="127.0.0.1").status_code == 200


class TestAWebUiOnOneAddressKeepsTheStrictReading:
    @pytest.mark.parametrize("host", [HOME, BRIDGE])
    def test_the_card_that_it_listens_on_is_not_this_computer_there(
        self, monkeypatch: pytest.MonkeyPatch, cards: Cards, host: str
    ) -> None:
        wall = open_to_every_network(Wall(monkeypatch, host=host))

        response = wall.call("/api/tasks", address=host)

        assert response.status_code == 401

    def test_no_card_is_read_for_it(
        self, monkeypatch: pytest.MonkeyPatch, cards: Cards
    ) -> None:
        wall = open_to_every_network(Wall(monkeypatch, host=HOME))

        wall.call("/api/tasks", address=HOME)

        assert cards.asked == 0

    def test_loopback_is_still_this_computer(
        self, monkeypatch: pytest.MonkeyPatch, cards: Cards
    ) -> None:
        wall = open_to_every_network(Wall(monkeypatch, host=HOME))

        assert wall.call("/api/tasks", address="127.0.0.1").status_code == 200


class TestAVisitorOfAProxyIsNotThisComputer:
    @pytest.mark.parametrize(
        "header",
        [
            "X-Forwarded-For",
            "x-forwarded-for",
            "Forwarded",
            "X-Real-IP",
            "X-Forwarded-Proto",
            "X-Forwarded-Host",
        ],
    )
    def test_a_proxy_that_connects_by_a_card_address_does_not_open_the_wall(
        self, wall: Wall, header: str
    ) -> None:
        response = wall.call(
            "/api/tasks", address=HOME, headers={header: "for=203.0.113.9"}
        )

        assert response.status_code == 401

    def test_a_visitor_who_shows_the_token_gets_in_through_the_proxy(
        self, wall: Wall
    ) -> None:
        response = wall.call(
            "/api/tasks",
            address=HOME,
            forwarded_for="203.0.113.9",
            headers=with_token(),
        )

        assert response.status_code == 200

    def test_a_proxy_on_loopback_names_its_visitor_as_before(self, wall: Wall) -> None:
        stranger = wall.call("/api/tasks", address="127.0.0.1", forwarded_for=LAN)
        owner = wall.call("/api/tasks", address="127.0.0.1", forwarded_for=HOME)
        plain = wall.call("/api/tasks", address="127.0.0.1")

        assert stranger.status_code == 401
        assert owner.status_code == 200
        assert plain.status_code == 200

    def test_a_header_that_names_a_card_does_not_make_a_stranger_local(
        self, wall: Wall
    ) -> None:
        response = wall.call("/api/tasks", address=LAN, forwarded_for=HOME)

        assert response.status_code == 401

    def test_the_proxy_on_loopback_that_names_a_stranger_last_is_believed(
        self, wall: Wall
    ) -> None:
        """``trusted_proxy_hops`` picks the last entry: what the proxy wrote, not what the visitor wrote."""
        response = wall.call(
            "/api/tasks", address="127.0.0.1", forwarded_for=f"{HOME}, {LAN}"
        )

        assert response.status_code == 401


class TestTheRoutesThatStartProgramsStayStrict:
    """The wall lets a card address in. The routes behind it keep their own rule."""

    def test_the_token_cannot_be_rotated_from_a_card_address(self, wall: Wall) -> None:
        response = wall.call(
            "/api/system/rotate-api-token", method="POST", address=HOME, json={}
        )

        assert response.status_code == 403

    def test_the_token_cannot_be_read_from_a_card_address(self, wall: Wall) -> None:
        response = wall.call("/api/system/api-token-info", address=HOME)

        assert response.status_code == 403

    def test_the_log_level_cannot_be_changed_from_a_card_address(
        self, wall: Wall
    ) -> None:
        response = wall.call(
            "/api/system/log-level",
            method="POST",
            address=HOME,
            json={"level": "DEBUG"},
        )

        assert response.status_code == 403

    def test_the_editor_cannot_be_started_from_a_card_address(self, wall: Wall) -> None:
        info = wall.call("/api/system/open-config-file/info", address=HOME)
        start = wall.call(
            "/api/system/open-config-file", method="POST", address=HOME, json={}
        )

        assert info.status_code == 403
        assert start.status_code == 403

    def test_the_same_routes_still_answer_on_loopback(self, wall: Wall) -> None:
        response = wall.call("/api/system/api-token-info", address="127.0.0.1")

        assert response.status_code == 200


class TestTheGuardOfAnOpenStream:
    def guard(
        self, wall: Wall, address: str, **headers: str
    ) -> Callable[[], bool] | None:
        with wall.ui.app.test_request_context(
            "/api/events",
            environ_overrides={"REMOTE_ADDR": address},
            headers=headers,
        ):
            g.client_ip = address
            return wall.ui._open_stream_guard()

    def test_a_stream_from_a_card_address_has_no_guard(self, wall: Wall) -> None:
        assert self.guard(wall, HOME) is None

    def test_a_stream_from_another_device_has_one(self, wall: Wall) -> None:
        assert callable(self.guard(wall, LAN))

    def test_a_stream_that_a_proxy_passed_on_has_one(self, wall: Wall) -> None:
        assert callable(self.guard(wall, HOME, **{"X-Forwarded-For": "203.0.113.9"}))


class TestTheStartupLine:
    class Recorder:
        def __init__(self) -> None:
            self.lines: list[str] = []

        def info(self, message: str, *args: Any, **kwargs: Any) -> None:
            self.lines.append(message)

    def start(self, monkeypatch: pytest.MonkeyPatch, host: str) -> list[str]:
        recorder = self.Recorder()
        monkeypatch.setattr(auth_routes, "logger", recorder)
        monkeypatch.setattr(
            auth_routes.AuthRoutesMixin, "_configured_api_token", lambda self: TOKEN
        )
        WebFeedbackUI(prompt="notice", task_id="notice", host=host, port=19192)
        return recorder.lines

    def test_it_says_that_this_computer_counts_by_its_own_addresses(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        lines = self.start(monkeypatch, "0.0.0.0")

        assert len(lines) == 1
        assert "network_security.api_token" in lines[0]
        assert "ai.local" in lines[0]
        assert TOKEN not in lines[0]

    def test_a_web_ui_on_one_address_does_not_say_it(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        lines = self.start(monkeypatch, LAN)

        assert len(lines) == 1
        assert "ai.local" not in lines[0]


class TestIsNetworkCardAddress:
    @pytest.mark.parametrize(
        "value",
        [
            HOME,
            f" {HOME} ",
            HOME_V6,
            HOME_V6.upper(),
            "2001:0db8:0000:0000:0000:0000:0000:0005",
            LINK_LOCAL,
            f"{LINK_LOCAL}%en0",
            f"::ffff:{HOME}",
            f"::FFFF:{HOME}",
        ],
    )
    def test_it_knows_every_spelling_of_a_card_address(
        self, value: str, cards: Cards
    ) -> None:
        assert is_network_card_address(value) is True

    @pytest.mark.parametrize(
        "value",
        [
            "",
            "   ",
            "localhost",
            "ai.local",
            "not an address",
            "192.168.10",
            "192.168.10.5.1",
            "192.168.10.6",
            "127.0.0.1",
            "::1",
            "0.0.0.0",
            "::",
            "224.0.0.251",
            "ff02::fb",
            "[2001:db8::5]",
            "192.168.10.5:8081",
            "192.168.10.5/32",
        ],
    )
    def test_it_does_not_know_anything_else(
        self, value: str, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        Cards(monkeypatch, [*CARDS, "127.0.0.1", "0.0.0.0", "224.0.0.251"])

        assert is_network_card_address(value) is False

    def test_it_asks_for_each_call(self, cards: Cards) -> None:
        is_network_card_address(HOME)
        is_network_card_address(HOME)
        cards.cards = []

        assert cards.asked == 2
        assert is_network_card_address(HOME) is False

    def test_with_the_real_cards_a_made_up_address_is_not_this_computer(self) -> None:
        # 192.0.2.0/24 is the range that documentation uses. No card has it.
        assert is_network_card_address("192.0.2.77") is False


class TestCarriesForwardingHeaders:
    @pytest.mark.parametrize(
        "names",
        [
            ["X-Forwarded-For"],
            ["Host", "x-forwarded-for"],
            ["X-FORWARDED-PROTO"],
            ["X-Forwarded-Anything-New"],
            ["Forwarded"],
            ["forwarded"],
            ["X-Real-IP"],
            ["Accept", "X-Real-Ip", "Cookie"],
            [" X-Forwarded-For "],
        ],
    )
    def test_a_header_that_a_proxy_adds_is_found(self, names: list[str]) -> None:
        assert carries_forwarding_headers(names) is True

    @pytest.mark.parametrize(
        "names",
        [
            [],
            ["Host"],
            ["Accept", "Cookie", "User-Agent", "Authorization", "X-API-Token"],
            ["Via"],
            ["X-Forward"],
            ["Forwarded-For"],
            ["X-Requested-With"],
            [""],
        ],
    )
    def test_any_other_header_is_not(self, names: list[str]) -> None:
        assert carries_forwarding_headers(names) is False

    def test_it_reads_a_generator(self) -> None:
        assert carries_forwarding_headers(name for name in ["Host", "Forwarded"])

    def test_the_names_are_lower_case(self) -> None:
        assert FORWARDING_HEADER_PREFIX.lower() == FORWARDING_HEADER_PREFIX
        assert all(name == name.lower() for name in FORWARDING_HEADERS)


class TestTheHookKeepsTheAddressOfTheConnection:
    """The wall must tell a browser on this computer from a proxy on it. Only the access-control
    hook reads the address of the connection: it keeps it in ``g`` next to the visitor's address."""

    def test_the_connection_is_the_proxy_and_the_client_is_the_visitor(
        self, wall: Wall
    ) -> None:
        with wall.ui.app.test_request_context(
            "/",
            environ_base={"REMOTE_ADDR": "127.0.0.1"},
            headers={"X-Forwarded-For": LAN},
        ):
            assert wall.ui._connection_ip() == "127.0.0.1"
            assert wall.ui._current_client_ip() == LAN

    def test_a_connection_from_elsewhere_is_itself_and_its_header_is_not_read(
        self, wall: Wall
    ) -> None:
        with wall.ui.app.test_request_context(
            "/",
            environ_base={"REMOTE_ADDR": HOME},
            headers={"X-Forwarded-For": "127.0.0.1"},
        ):
            assert wall.ui._connection_ip() == HOME
            assert wall.ui._current_client_ip() == HOME

    def test_a_connection_without_an_address_gives_an_empty_text(
        self, wall: Wall
    ) -> None:
        with wall.ui.app.test_request_context("/", environ_base={"REMOTE_ADDR": " "}):
            assert wall.ui._connection_ip() == ""
