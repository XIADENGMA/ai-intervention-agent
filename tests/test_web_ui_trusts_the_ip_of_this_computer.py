"""A Web UI on ``0.0.0.0`` answers a browser that opens it by an IP address of this computer.

When ``ai.local`` does not resolve (a guest Wi-Fi drops multicast, or the record is not yet published
after a network switch), the way in is ``http://<IP address of this computer>:<port>``. The Host check
refused that with ``400``, the sign-in ``POST /api/session`` included, because a Web UI on ``0.0.0.0``
trusted only ``localhost``, ``127.0.0.1``, ``::1`` and the mDNS name. The troubleshooting guide said
that the address works.

What the tests pin:

* the reader of the addresses: how it spells them, what it leaves out, and that it asks the machine on
  every call;
* the collection that Flask reads as ``TRUSTED_HOSTS``: the fixed names first, the addresses only when
  no name matched, never empty, true without a read, and read again at each walk, so a network switch
  changes the answer and nothing restarts;
* ``build_trusted_hosts``: only a Web UI that listens on every address trusts the addresses, and no
  spelling of the unspecified address becomes a trusted name;
* Werkzeug's check and the real app agree for IPv4 and for IPv6 in any spelling, and what must stay
  refused stays refused (``0.0.0.0``, a domain name, a name that starts with an address, an address
  that this computer does not have);
* sign-in by address works, and a write from another site is still refused;
* real sockets: a client that connects to an address of this computer and sends that address as
  ``Host``.
"""

from __future__ import annotations

import http.client
import json
import socket
import sys
import threading
from collections.abc import Iterator
from dataclasses import dataclass
from ipaddress import ip_address
from typing import Any, NamedTuple

import psutil
import pytest
from flask.testing import FlaskClient
from werkzeug.exceptions import SecurityError
from werkzeug.sansio import utils as werkzeug_utils
from werkzeug.serving import BaseWSGIServer, make_server

from ai_intervention_agent import web_ui_security
from ai_intervention_agent import web_ui_validators as validators
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_auth import session_cookie_name, session_cookie_value
from ai_intervention_agent.web_ui_security import (
    TrustedHosts,
    build_trusted_hosts,
    ensure_ipv6_trusted_hosts_support,
    this_computer_hosts,
)
from tests.test_web_ui_token_wall_over_sockets import address_of_this_computer

PORT = 19291
TOKEN = "ip-host-token-0123456789-abcdefghi"
# A visitor of a reverse proxy on this computer that connects by an address of its network card.
PROXIED = {"X-Forwarded-For": "203.0.113.9"}
LAN_CLIENT = "192.168.31.50"
FIXED = ("localhost", "127.0.0.1", "[::1]", "ai.local")


class Card(NamedTuple):
    """What ``psutil.net_if_addrs`` gives for one address of a network card."""

    family: int
    address: str
    netmask: str | None = None
    broadcast: str | None = None
    ptp: str | None = None


def v4(address: str) -> Card:
    return Card(socket.AF_INET, address)


def v6(address: str) -> Card:
    return Card(socket.AF_INET6, address)


Cards = dict[str, list[Card]]

HOME: Cards = {
    "lo0": [v4("127.0.0.1"), v6("::1"), v6("fe80::1%lo0")],
    "en0": [
        v4("192.168.31.167"),
        v6("fe80::1026:39aa:19db:a61a%en0"),
        v6("240E:391:E2F:22C0:0:0:0:167"),
        Card(psutil.AF_LINK, "aa:bb:cc:dd:ee:ff"),
    ],
    "bridge100": [v4("192.168.128.1")],
    "utun6": [v4("100.64.0.9")],
    "en4": [],
}
HOME_HOSTS = [
    "[fe80::1]",
    "192.168.31.167",
    "[fe80::1026:39aa:19db:a61a]",
    "[240e:391:e2f:22c0::167]",
    "192.168.128.1",
    "100.64.0.9",
]
CAFE: Cards = {
    "lo0": [v4("127.0.0.1"), v6("::1")],
    "en0": [v4("10.20.30.40")],
}


class Network:
    """The network cards of a pretend computer. ``switch_to`` is a move to another Wi-Fi."""

    def __init__(self, monkeypatch: pytest.MonkeyPatch, cards: Cards) -> None:
        self.cards = cards
        self.reads = 0
        monkeypatch.setattr(psutil, "net_if_addrs", self._read)

    def _read(self) -> Cards:
        self.reads += 1
        return {name: list(addresses) for name, addresses in self.cards.items()}

    def switch_to(self, cards: Cards) -> None:
        self.cards = cards


@pytest.fixture
def home(monkeypatch: pytest.MonkeyPatch) -> Network:
    return Network(monkeypatch, HOME)


class Addresses:
    """A stand-in for ``this_computer_hosts`` that counts how often it is asked."""

    def __init__(self, monkeypatch: pytest.MonkeyPatch, now: list[str]) -> None:
        self.now = now
        self.reads = 0
        monkeypatch.setattr(web_ui_security, "this_computer_hosts", self)

    def __call__(self) -> list[str]:
        self.reads += 1
        return list(self.now)


# --- the reader of the addresses ---------------------------------------------------------------


class TestTheReaderOfTheAddresses:
    def test_each_address_is_spelled_the_way_a_host_header_spells_it(
        self, home: Network
    ) -> None:
        assert this_computer_hosts() == HOME_HOSTS

    def test_loopback_unspecified_and_multicast_addresses_are_left_out(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        Network(
            monkeypatch,
            {
                "lo": [v4("127.0.0.1"), v4("127.0.0.2"), v6("::1")],
                "odd": [v4("0.0.0.0"), v6("::"), v6("0:0:0:0:0:0:0:0")],
                "mcast": [v4("224.0.0.251"), v6("ff02::fb")],
            },
        )

        assert this_computer_hosts() == []

    @pytest.mark.parametrize(
        "text", ["", "garbage", "1.2.3", "999.1.1.1", "fe80::zz%en0", "1.2.3.4.5"]
    )
    def test_text_that_is_no_address_is_skipped(
        self, monkeypatch: pytest.MonkeyPatch, text: str
    ) -> None:
        Network(monkeypatch, {"en0": [v4(text), v6(text), v4("192.168.1.2")]})

        assert this_computer_hosts() == ["192.168.1.2"]

    def test_only_internet_addresses_count_not_the_hardware_address(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        Network(
            monkeypatch,
            {
                "en0": [
                    Card(psutil.AF_LINK, "aa:bb:cc:dd:ee:ff"),
                    # The family decides, not the text: this is a hardware address that looks like one.
                    Card(psutil.AF_LINK, "192.168.9.9"),
                ]
            },
        )

        assert this_computer_hosts() == []

    def test_an_address_on_two_cards_is_listed_once_in_the_order_found(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        Network(
            monkeypatch,
            {
                "en0": [v4("192.168.1.2"), v4("10.0.0.5")],
                "en1": [v4("10.0.0.5"), v4("172.16.0.9")],
            },
        )

        assert this_computer_hosts() == ["192.168.1.2", "10.0.0.5", "172.16.0.9"]

    def test_ipv6_is_lower_case_compressed_and_without_a_zone(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        Network(
            monkeypatch,
            {
                "en0": [
                    v6("2001:DB8:0:0:0:0:0:10"),
                    v6("FE80:0:0:0:ABCD:1:2:3%en0"),
                ]
            },
        )

        assert this_computer_hosts() == ["[2001:db8::10]", "[fe80::abcd:1:2:3]"]

    @pytest.mark.parametrize("failure", [OSError("no"), PermissionError("denied")])
    def test_a_card_list_that_cannot_be_read_gives_nothing(
        self, monkeypatch: pytest.MonkeyPatch, failure: Exception
    ) -> None:
        def refuse() -> Cards:
            raise failure

        monkeypatch.setattr(psutil, "net_if_addrs", refuse)

        assert this_computer_hosts() == []

    def test_a_missing_psutil_gives_nothing(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setitem(sys.modules, "psutil", None)

        assert this_computer_hosts() == []

    def test_it_asks_the_machine_on_every_call(self, home: Network) -> None:
        assert this_computer_hosts() == HOME_HOSTS
        home.switch_to(CAFE)

        assert this_computer_hosts() == ["10.20.30.40"]
        assert home.reads == 2

    def test_a_card_with_no_address_does_no_harm(self, home: Network) -> None:
        assert "en4" in home.cards
        assert home.cards["en4"] == []
        assert this_computer_hosts() == HOME_HOSTS


# --- the collection that Flask reads -----------------------------------------------------------


class TestTheCollectionOfTrustedHosts:
    def test_the_names_come_first_and_then_the_addresses(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        Addresses(monkeypatch, ["192.168.1.2", "[2001:db8::1]"])

        hosts = TrustedHosts(FIXED, this_computer=True)

        assert list(hosts) == [*FIXED, "192.168.1.2", "[2001:db8::1]"]
        assert hosts.names == FIXED

    def test_a_walk_that_stops_at_a_name_never_reads_the_addresses(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        reader = Addresses(monkeypatch, ["192.168.1.2"])
        hosts = TrustedHosts(FIXED, this_computer=True)

        assert any(entry == "localhost" for entry in hosts)
        assert werkzeug_utils.get_host("http", "ai.local:8081", None, hosts)
        assert werkzeug_utils.get_host("http", "localhost", None, hosts)
        assert reader.reads == 0

    def test_it_is_true_without_reading_the_addresses(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        reader = Addresses(monkeypatch, ["192.168.1.2"])
        hosts = TrustedHosts(FIXED, this_computer=True)

        assert bool(hosts) is True
        assert (not hosts) is False
        assert reader.reads == 0

    def test_each_walk_reads_the_addresses_again(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        reader = Addresses(monkeypatch, ["192.168.1.2"])
        hosts = TrustedHosts(FIXED, this_computer=True)

        # Unpacking is one plain walk. ``list(hosts)`` would also ask ``len(hosts)`` first.
        *_, newest = hosts
        assert newest == "192.168.1.2"
        reader.now = ["10.20.30.40"]
        *_, newest = hosts
        assert newest == "10.20.30.40"
        assert reader.reads == 2

    def test_a_network_switch_changes_what_werkzeug_trusts_with_no_new_collection(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        reader = Addresses(monkeypatch, ["192.168.1.2"])
        hosts = TrustedHosts(FIXED, this_computer=True)
        assert werkzeug_utils.get_host("http", "192.168.1.2:8081", None, hosts)
        with pytest.raises(SecurityError):
            werkzeug_utils.get_host("http", "10.20.30.40:8081", None, hosts)

        reader.now = ["10.20.30.40"]

        assert werkzeug_utils.get_host("http", "10.20.30.40:8081", None, hosts)
        with pytest.raises(SecurityError):
            werkzeug_utils.get_host("http", "192.168.1.2:8081", None, hosts)

    def test_without_this_computer_the_addresses_are_never_read(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        reader = Addresses(monkeypatch, ["192.168.1.2"])
        hosts = TrustedHosts(FIXED)

        assert list(hosts) == list(FIXED)
        assert "192.168.1.2" not in hosts
        assert len(hosts) == len(FIXED)
        assert hosts.this_computer is False
        assert reader.reads == 0

    def test_in_len_and_repr_see_the_same_entries_as_a_walk(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        Addresses(monkeypatch, ["192.168.1.2"])
        hosts = TrustedHosts(FIXED, this_computer=True)

        assert "192.168.1.2" in hosts
        assert "localhost" in hosts
        assert "10.0.0.1" not in hosts
        assert 5 not in hosts
        assert len(hosts) == len(FIXED) + 1
        assert (
            repr(hosts)
            == "TrustedHosts(['localhost', '127.0.0.1', '[::1]', 'ai.local'], this_computer=True)"
        )

    def test_two_collections_are_equal_when_names_and_the_switch_are_equal(
        self,
    ) -> None:
        assert TrustedHosts(FIXED, this_computer=True) == TrustedHosts(
            list(FIXED), this_computer=True
        )
        assert TrustedHosts(FIXED, this_computer=True) != TrustedHosts(FIXED)
        assert TrustedHosts(FIXED) != TrustedHosts(FIXED[:-1])
        assert TrustedHosts(FIXED) != list(FIXED)

    def test_an_empty_list_of_names_is_refused_because_it_would_trust_everything(
        self,
    ) -> None:
        with pytest.raises(ValueError, match="trusts every Host"):
            TrustedHosts([], this_computer=True)
        assert werkzeug_utils.host_is_trusted("evil.example", [])

    def test_the_names_are_kept_as_given_even_if_the_caller_changes_its_list(
        self,
    ) -> None:
        given = ["localhost"]
        hosts = TrustedHosts(given)
        given.append("evil.example")

        assert hosts.names == ("localhost",)


# --- what the builder decides ------------------------------------------------------------------


class TestWhoTrustsTheAddresses:
    @pytest.mark.parametrize(
        "host", ["0.0.0.0", "::", "[::]", "0:0:0:0:0:0:0:0", "::0", ""]
    )
    def test_a_web_ui_on_every_address_trusts_them(self, host: str) -> None:
        hosts = build_trusted_hosts(host=host)

        assert hosts.this_computer is True
        assert hosts.names == FIXED

    @pytest.mark.parametrize(
        "host",
        [
            "127.0.0.1",
            "localhost",
            "::1",
            "[::1]",
            "192.168.1.10",
            "2001:db8::10",
            "ai.example.com",
        ],
    )
    def test_a_web_ui_on_one_address_trusts_that_one_and_no_other(
        self, host: str
    ) -> None:
        hosts = build_trusted_hosts(host=host)

        assert hosts.this_computer is False

    def test_the_fixed_names_are_what_they_were(self) -> None:
        hosts = build_trusted_hosts(
            host="192.168.1.10",
            mdns_hostname="Lab-AI.local.",
            external_base_url="https://ai.example.com:8443/ui",
            configured_trusted_hosts=["proxy.internal:9443", "*.example.com"],
        )

        assert hosts.names == (
            "localhost",
            "127.0.0.1",
            "[::1]",
            "192.168.1.10",
            "lab-ai.local",
            "ai.example.com",
            "proxy.internal",
        )

    @pytest.mark.parametrize(
        "entry", ["0.0.0.0", "::", "[::]", "0:0:0:0:0:0:0:0", "::0", "[::0]:8080"]
    )
    def test_no_spelling_of_the_unspecified_address_is_a_trusted_name(
        self, entry: str
    ) -> None:
        hosts = build_trusted_hosts(host="127.0.0.1", configured_trusted_hosts=[entry])

        assert hosts.names == FIXED

    def test_the_bind_address_in_any_unspecified_spelling_is_no_name_either(
        self,
    ) -> None:
        assert build_trusted_hosts(host="0:0:0:0:0:0:0:0").names == FIXED


# --- Werkzeug's own check ----------------------------------------------------------------------


@pytest.fixture
def hosts_at_home(home: Network) -> TrustedHosts:
    ensure_ipv6_trusted_hosts_support()
    return build_trusted_hosts(host="0.0.0.0")


class TestWerkzeugAnswersForAnAddressOfThisComputer:
    @pytest.mark.parametrize(
        "host",
        [
            "192.168.31.167",
            "192.168.31.167:8081",
            "192.168.128.1:8081",
            "100.64.0.9:19291",
            "[240e:391:e2f:22c0::167]:8081",
            "[240E:391:E2F:22C0::167]",
            "[240e:391:e2f:22c0:0:0:0:167]:8081",
            "[fe80::1026:39aa:19db:a61a]:8081",
        ],
    )
    def test_a_host_that_is_an_address_of_this_computer_is_trusted(
        self, hosts_at_home: TrustedHosts, host: str
    ) -> None:
        assert werkzeug_utils.get_host("http", host, None, hosts_at_home) == host

    @pytest.mark.parametrize(
        "host",
        [
            "10.20.30.40:8081",
            "192.168.31.16:8081",
            "192.168.31.168",
            "[240e:391:e2f:22c0::168]:8081",
            "[2001:db8::1]:8081",
            "0.0.0.0:8081",
            "[::]:8081",
            "evil.example:8081",
            "localhost.evil.example",
            "192.168.31.167.evil.example:8081",
            "evil.example.192.168.31.167",
            "192.168.031.167",
            "192.168.31.167:0",
            "192.168.31.167:65536",
            "192.168.31.167:8081:8081",
            "192.168.31.167/",
            " 192.168.31.167",
            "192.168.31.167@evil.example",
            "[192.168.31.167]:8081",
            "",
        ],
    )
    def test_any_other_host_is_refused(
        self, hosts_at_home: TrustedHosts, host: str
    ) -> None:
        with pytest.raises(SecurityError):
            werkzeug_utils.get_host("http", host, None, hosts_at_home)

    def test_the_number_forms_of_an_address_are_refused(
        self, hosts_at_home: TrustedHosts
    ) -> None:
        number = int(ip_address("192.168.31.167"))

        for host in (str(number), hex(number), oct(number), f"0{number:o}"):
            with pytest.raises(SecurityError):
                werkzeug_utils.get_host("http", f"{host}:8081", None, hosts_at_home)

    def test_the_address_is_trusted_with_the_port_of_https_too(
        self, hosts_at_home: TrustedHosts
    ) -> None:
        assert werkzeug_utils.get_host(
            "https", "192.168.31.167:443", None, hosts_at_home
        )

    def test_a_computer_whose_cards_cannot_be_read_trusts_no_address(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        ensure_ipv6_trusted_hosts_support()

        def refuse() -> Cards:
            raise OSError("no")

        monkeypatch.setattr(psutil, "net_if_addrs", refuse)
        hosts = build_trusted_hosts(host="0.0.0.0")

        assert werkzeug_utils.get_host("http", "localhost:8081", None, hosts)
        with pytest.raises(SecurityError):
            werkzeug_utils.get_host("http", "192.168.31.167:8081", None, hosts)


# --- the real app ------------------------------------------------------------------------------


def make_ui(host: str, monkeypatch: pytest.MonkeyPatch | None = None) -> WebFeedbackUI:
    ui = WebFeedbackUI(prompt="ip hosts", task_id="ip-hosts", host=host, port=PORT)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    if monkeypatch is not None:
        monkeypatch.setattr(ui, "_configured_api_token", lambda: TOKEN)
    return ui


def ask(
    ui: WebFeedbackUI,
    host: str,
    path: str = "/api/health",
    *,
    method: str = "GET",
    remote: str = "127.0.0.1",
    client: FlaskClient | None = None,
    headers: dict[str, str] | None = None,
    **kwargs: Any,
) -> Any:
    return (client or ui.app.test_client()).open(
        path,
        method=method,
        headers={"Host": host, **(headers or {})},
        environ_overrides={"REMOTE_ADDR": remote},
        buffered=True,
        **kwargs,
    )


class TestTheRealApp:
    def test_the_app_holds_the_collection_for_the_bind_it_was_given(self) -> None:
        wide = make_ui("0.0.0.0").app.config["TRUSTED_HOSTS"]
        narrow = make_ui("127.0.0.1").app.config["TRUSTED_HOSTS"]

        assert isinstance(wide, TrustedHosts)
        assert wide.this_computer is True
        assert isinstance(narrow, TrustedHosts)
        assert narrow.this_computer is False

    def test_the_address_works_and_a_network_switch_moves_it_with_no_restart(
        self, home: Network
    ) -> None:
        ui = make_ui("0.0.0.0")
        assert ask(ui, f"192.168.31.167:{PORT}").status_code == 200
        assert ask(ui, f"10.20.30.40:{PORT}").status_code == 400

        home.switch_to(CAFE)

        assert ask(ui, f"10.20.30.40:{PORT}").status_code == 200
        assert ask(ui, f"192.168.31.167:{PORT}").status_code == 400
        assert ask(ui, f"localhost:{PORT}").status_code == 200
        assert ask(ui, f"ai.local:{PORT}").status_code == 200

    def test_the_ipv6_address_works_too(self, home: Network) -> None:
        ui = make_ui("0.0.0.0")

        assert ask(ui, f"[240e:391:e2f:22c0::167]:{PORT}").status_code == 200
        assert ask(ui, f"[240e:391:e2f:22c0::168]:{PORT}").status_code == 400

    def test_a_web_ui_on_loopback_does_not_open_to_the_address(
        self, home: Network
    ) -> None:
        ui = make_ui("127.0.0.1")

        assert ask(ui, f"localhost:{PORT}").status_code == 200
        assert ask(ui, f"192.168.31.167:{PORT}").status_code == 400

    def test_a_web_ui_on_one_lan_address_trusts_that_address_and_no_other_one(
        self, home: Network
    ) -> None:
        ui = make_ui("192.168.31.167")

        assert ask(ui, f"192.168.31.167:{PORT}").status_code == 200
        assert ask(ui, f"192.168.128.1:{PORT}").status_code == 400
        assert ask(ui, f"100.64.0.9:{PORT}").status_code == 400

    def test_a_domain_name_is_still_refused_whoever_asks(self, home: Network) -> None:
        ui = make_ui("0.0.0.0")

        for remote in ("127.0.0.1", LAN_CLIENT, "192.168.31.167"):
            assert ask(ui, f"evil.example:{PORT}", remote=remote).status_code == 400
            assert ask(ui, f"0.0.0.0:{PORT}", remote=remote).status_code == 400

    def test_the_names_still_work_when_the_cards_cannot_be_read(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        def refuse() -> Cards:
            raise OSError("no")

        monkeypatch.setattr(psutil, "net_if_addrs", refuse)
        ui = make_ui("0.0.0.0")

        assert ask(ui, f"localhost:{PORT}").status_code == 200
        assert ask(ui, f"192.168.31.167:{PORT}").status_code == 400

    def test_a_phone_signs_in_by_the_address_and_the_cookie_lets_it_in(
        self, home: Network, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        ui = make_ui("0.0.0.0", monkeypatch)
        host = f"192.168.31.167:{PORT}"
        phone = ui.app.test_client()  # one browser: one cookie jar

        page = ask(ui, host, "/", remote=LAN_CLIENT, client=phone)
        assert page.status_code == 401
        assert b'id="sign-in-form"' in page.data

        signed_in = ask(
            ui,
            host,
            "/api/session",
            method="POST",
            remote=LAN_CLIENT,
            client=phone,
            json={"token": TOKEN},
        )
        assert signed_in.status_code == 200
        assert signed_in.headers["Set-Cookie"].startswith(
            f"{session_cookie_name(PORT)}={session_cookie_value(TOKEN)};"
        )

        for path in ("/api/tasks", "/"):
            answer = ask(ui, host, path, remote=LAN_CLIENT, client=phone)
            assert answer.status_code == 200, path
        assert b'id="sign-in-form"' not in answer.data

    def test_the_page_of_that_address_may_write_to_itself(
        self, home: Network, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        ui = make_ui("0.0.0.0", monkeypatch)
        host = f"192.168.31.167:{PORT}"

        answer = ask(
            ui,
            host,
            "/api/session",
            method="POST",
            remote=LAN_CLIENT,
            headers={
                "Origin": f"http://{host}",
                "Sec-Fetch-Site": "same-origin",
            },
            json={"token": TOKEN},
        )

        assert answer.status_code == 200

    def test_a_page_of_another_site_still_cannot_write_by_the_address(
        self, home: Network, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        ui = make_ui("0.0.0.0", monkeypatch)
        host = f"192.168.31.167:{PORT}"

        answer = ask(
            ui,
            host,
            "/api/session",
            method="POST",
            remote=LAN_CLIENT,
            headers={"Origin": "https://evil.example", "Sec-Fetch-Site": "cross-site"},
            json={"token": TOKEN},
        )

        assert answer.status_code == 403
        assert answer.get_json()["error"] == "cross_origin_write_blocked"
        assert answer.headers.getlist("Set-Cookie") == []

    def test_a_rebound_domain_gets_nothing_even_with_the_right_token(
        self, home: Network, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        ui = make_ui("0.0.0.0", monkeypatch)

        answer = ask(
            ui,
            f"evil.example:{PORT}",
            "/api/session",
            method="POST",
            remote=LAN_CLIENT,
            json={"token": TOKEN},
        )

        assert answer.status_code == 400
        assert answer.headers.getlist("Set-Cookie") == []

    def test_the_address_costs_a_fixed_name_nothing(self, home: Network) -> None:
        ui = make_ui("0.0.0.0")
        home.reads = 0

        for _ in range(5):
            assert ask(ui, f"localhost:{PORT}").status_code == 200
            assert ask(ui, f"ai.local:{PORT}").status_code == 200

        assert home.reads == 0


# --- real sockets ------------------------------------------------------------------------------


@dataclass
class Running:
    lan: str
    port: int
    ui: WebFeedbackUI

    def ask(
        self,
        path: str,
        *,
        method: str = "GET",
        host: str | None = None,
        headers: dict[str, str] | None = None,
        body: Any = None,
    ) -> tuple[int, http.client.HTTPMessage, bytes]:
        """Connect to the address of this computer. ``host`` unset: the client names that address."""
        connection = http.client.HTTPConnection(self.lan, self.port, timeout=10)
        sent = dict(headers or {})
        if host is not None:
            sent["Host"] = host
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            sent["Content-Type"] = "application/json"
        try:
            connection.request(method, path, body=data, headers=sent)
            response = connection.getresponse()
            return response.status, response.msg, response.read()
        finally:
            connection.close()


@pytest.fixture
def running(monkeypatch: pytest.MonkeyPatch) -> Iterator[Running]:
    lan = address_of_this_computer()
    if lan is None:
        pytest.skip("this computer has no address outside loopback")
    ui = WebFeedbackUI(prompt="sockets", task_id="sockets", host="0.0.0.0", port=0)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    ui.network_security_config = validators.validate_network_security_config(
        {"allowed_networks": ["127.0.0.0/8", f"{lan}/32"]}
    )
    monkeypatch.setattr(ui, "_configured_api_token", lambda: TOKEN)
    server: BaseWSGIServer = make_server("0.0.0.0", 0, ui.app, threaded=True)
    ui.port = server.server_port
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield Running(lan=lan, port=server.server_port, ui=ui)
    finally:
        server.shutdown()
        thread.join(timeout=10)
        server.server_close()


class TestOverRealSockets:
    def test_the_address_that_the_client_types_is_let_in(
        self, running: Running
    ) -> None:
        status, _headers, body = running.ask("/api/health")

        assert status == 200
        assert json.loads(body)["status"] == "ok"

    def test_the_page_by_address_opens_on_this_computer_and_is_not_a_400(
        self, running: Running
    ) -> None:
        # The browser is on this computer: the kernel sends from the address that it connected to.
        status, _headers, body = running.ask("/")

        assert status == 200
        assert b'id="sign-in-form"' not in body

    def test_the_page_by_address_asks_a_visitor_of_a_proxy_for_the_token_and_is_not_a_400(
        self, running: Running
    ) -> None:
        # One computer cannot play a phone, so the visitor is one that a proxy on it passes on.
        status, _headers, body = running.ask("/", headers=PROXIED)

        assert status == 401
        assert b'id="sign-in-form"' in body

    def test_signing_in_by_address_works_and_the_cookie_lets_the_browser_in(
        self, running: Running
    ) -> None:
        status, headers, _body = running.ask(
            "/api/session", method="POST", body={"token": TOKEN}, headers=PROXIED
        )
        assert status == 200
        cookie = {"Cookie": headers["Set-Cookie"].split(";", 1)[0], **PROXIED}

        assert running.ask("/api/tasks", headers=PROXIED)[0] == 401
        assert running.ask("/api/tasks", headers=cookie)[0] == 200
        status, _headers, body = running.ask("/", headers=cookie)
        assert status == 200
        assert b'id="sign-in-form"' not in body

    def test_a_name_that_is_not_ours_is_still_a_400_on_that_connection(
        self, running: Running
    ) -> None:
        for host in (f"evil.example:{running.port}", f"0.0.0.0:{running.port}"):
            status, _headers, _body = running.ask("/api/health", host=host)

            assert status == 400, host

    def test_the_name_ai_local_still_works_on_that_connection(
        self, running: Running
    ) -> None:
        status, _headers, _body = running.ask(
            "/api/health", host=f"ai.local:{running.port}"
        )

        assert status == 200
