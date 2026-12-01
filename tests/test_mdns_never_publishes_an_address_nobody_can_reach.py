"""``ai.local`` must point to an address that another device on the network can reach.

Found in a real run on a Mac that runs Surge. The test switched the network cards away one by
one. When no Wi-Fi address was left, the publisher took the address of the default route. On that
Mac the default route goes through the TUN of the proxy, ``198.18.0.1``. ``dns-sd -G v4`` then
answered ``198.18.0.1`` for ``ai.local``, and it kept answering that until the next network
change. No phone can reach that address. The old record, which pointed to nothing, was bad. This
record was just as bad.

The rules that the tests pin:

* tunnels (VPN, the TUN of a proxy), macOS system interfaces and the ``198.18.0.0/15`` range are
  never published, and neither are the addresses of container and virtual machine bridges;
* with no usable address nothing is published, and the publisher says so at INFO, not ERROR:
  switching networks makes this normal, and the watcher publishes when an address comes back;
* two exceptions keep working machines working: a bridge or virtual switch that carries the default
  route (Hyper-V "vEthernet (External)"), and a card list that cannot be read at all;
* the choice does not depend on the order in which the system lists the cards.
"""

from __future__ import annotations

import itertools
import logging
import socket
from collections.abc import Generator
from contextlib import contextmanager
from types import SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

import pytest

from ai_intervention_agent import web_ui_mdns_utils as utils
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.web_ui_mdns import MdnsMixin

Cards = dict[str, list[str]]


@contextmanager
def machine(
    cards: Cards, *, route: str | None = None, down: tuple[str, ...] = ()
) -> Generator[None]:
    """A computer with these network cards (name -> IPv4 addresses) and this default route."""
    addresses = {
        name: [
            SimpleNamespace(family=socket.AF_INET, address=address) for address in addrs
        ]
        for name, addrs in cards.items()
    }
    stats = {name: SimpleNamespace(isup=name not in down) for name in cards}
    with (
        patch("psutil.net_if_addrs", return_value=addresses),
        patch("psutil.net_if_stats", return_value=stats),
        patch.object(utils, "_get_default_route_ipv4", return_value=route),
    ):
        yield


def published(cards: Cards, **kwargs: Any) -> str | None:
    with machine(cards, **kwargs):
        return utils.detect_best_publish_ipv4("0.0.0.0")


SURGE_MAC_ONLINE: Cards = {
    "lo0": ["127.0.0.1"],
    "en0": ["192.168.10.5"],
    "bridge100": ["192.168.64.1"],
    "utun4": ["198.18.0.1"],
}

SURGE_MAC_OFFLINE: Cards = {
    "lo0": ["127.0.0.1"],
    "en0": [],
    "bridge100": ["192.168.64.1"],
    "utun4": ["198.18.0.1"],
}


class TestNothingIsPublishedThatNobodyCanReach:
    def test_the_tunnel_of_a_proxy_is_not_published_when_the_wifi_is_gone(
        self,
    ) -> None:
        assert published(SURGE_MAC_OFFLINE, route="198.18.0.1") is None

    def test_the_wifi_address_is_published_while_the_tunnel_is_the_default_route(
        self,
    ) -> None:
        assert published(SURGE_MAC_ONLINE, route="198.18.0.1") == "192.168.10.5"

    def test_the_wifi_address_is_published_when_it_carries_the_route(self) -> None:
        assert published(SURGE_MAC_ONLINE, route="192.168.10.5") == "192.168.10.5"

    def test_a_virtual_machine_bridge_alone_is_not_published(self) -> None:
        cards = {"lo0": ["127.0.0.1"], "bridge100": ["192.168.64.1"]}
        assert published(cards, route=None) is None

    def test_a_container_bridge_alone_is_not_published(self) -> None:
        cards = {"lo": ["127.0.0.1"], "docker0": ["172.17.0.1"], "eth0": []}
        assert published(cards, route=None) is None

    def test_a_vpn_card_alone_is_not_published(self) -> None:
        cards = {"lo": ["127.0.0.1"], "tailscale0": ["100.101.102.103"]}
        assert published(cards, route="100.101.102.103") is None

    def test_an_address_in_the_proxy_range_is_never_taken(self) -> None:
        cards = {"en0": ["198.18.5.5"]}
        assert published(cards, route=None) is None

    def test_a_card_that_is_down_is_not_taken(self) -> None:
        cards = {"en0": ["192.168.10.5"]}
        assert published(cards, route=None, down=("en0",)) is None

    def test_no_card_at_all_gives_nothing(self) -> None:
        assert published({"lo0": ["127.0.0.1"]}, route=None) is None


class TestTwoMachinesThatWorkKeepWorking:
    def test_a_virtual_switch_that_carries_the_default_route_is_the_network(
        self,
    ) -> None:
        cards = {"Loopback Pseudo-Interface 1": ["127.0.0.1"]}
        cards["vEthernet (External)"] = ["192.168.1.20"]
        assert published(cards, route="192.168.1.20") == "192.168.1.20"

    def test_a_bridge_that_does_not_carry_the_route_is_not_the_network(self) -> None:
        cards = {"vEthernet (Default Switch)": ["172.28.80.1"]}
        assert published(cards, route="10.0.0.9") is None

    def test_a_card_list_that_cannot_be_read_falls_back_to_the_route(self) -> None:
        with (
            patch("psutil.net_if_addrs", side_effect=OSError("denied")),
            patch.object(utils, "_get_default_route_ipv4", return_value="10.0.0.7"),
        ):
            assert utils.detect_best_publish_ipv4("0.0.0.0") == "10.0.0.7"

    def test_a_bridge_that_a_person_named_br0_is_a_real_card(self) -> None:
        cards = {"lo": ["127.0.0.1"], "br0": ["192.168.1.2"], "eth0": []}
        assert published(cards, route="192.168.1.2") == "192.168.1.2"

    def test_a_concrete_bind_address_is_used_as_given(self) -> None:
        with machine(SURGE_MAC_OFFLINE, route="198.18.0.1"):
            assert utils.detect_best_publish_ipv4("192.168.10.77") == "192.168.10.77"


class TestTheChoiceDoesNotDependOnTheOrderOfTheCards:
    CARDS = (
        ("bridge100", ["192.168.64.1"]),
        ("en0", ["192.168.10.5"]),
        ("en1", ["192.168.10.6"]),
        ("utun4", ["198.18.0.1"]),
        ("anpi0", []),
    )

    def test_every_order_gives_the_same_address_without_a_route(self) -> None:
        answers = {
            published(dict(order), route=None)
            for order in itertools.permutations(self.CARDS)
        }
        assert answers == {"192.168.10.5"}

    def test_every_order_gives_the_same_list(self) -> None:
        listings = set()
        for order in itertools.permutations(self.CARDS):
            with machine(dict(order)):
                listings.add(tuple(utils._list_non_loopback_ipv4()))
        assert listings == {("192.168.10.5", "192.168.10.6")}

    def test_a_card_that_looks_like_wifi_or_ethernet_comes_before_another_one(
        self,
    ) -> None:
        cards = {"foo0": ["192.168.1.6"], "en0": ["192.168.1.5"]}
        with machine(cards):
            assert utils._list_non_loopback_ipv4() == ["192.168.1.5", "192.168.1.6"]

    def test_a_private_address_comes_before_a_public_one(self) -> None:
        cards = {"en0": ["8.8.4.4"], "en1": ["10.0.0.5"]}
        with machine(cards):
            assert utils._list_non_loopback_ipv4() == ["10.0.0.5", "8.8.4.4"]

    def test_the_listing_with_bridges_keeps_them_but_not_tunnels(self) -> None:
        with machine(SURGE_MAC_ONLINE):
            assert utils._list_non_loopback_ipv4(prefer_physical=False) == [
                "192.168.10.5",
                "192.168.64.1",
            ]

    def test_the_snapshot_lists_the_physical_cards_only(self) -> None:
        with machine(SURGE_MAC_ONLINE):
            assert utils.network_addresses() == ("192.168.10.5",)


class TestWhichNamesAreVirtual:
    @pytest.mark.parametrize(
        "name",
        [
            "lo",
            "lo0",
            "docker0",
            "br-3f2a1b",
            "veth12ab",
            "virbr0",
            "vmnet8",
            "cni0",
            "flannel.1",
            "lxcbr0",
            "lxdbr0",
            "podman0",
            "vboxnet0",
            "cali1234abcd",
            "kube-ipvs0",
            "bridge0",
            "bridge100",
            "vmenet0",
            "vnic0",
            "utun4",
            "tun0",
            "tap0",
            "wg0",
            "tailscale0",
            "ppp0",
            "ipsec0",
            "awdl0",
            "llw0",
            "anpi0",
            "anpi1",
            "ap1",
            "gif0",
            "stf0",
            "vEthernet (WSL)",
            "VMware Network Adapter VMnet8",
            "VirtualBox Host-Only Network",
        ],
    )
    def test_these_are_not_the_network_of_the_computer(self, name: str) -> None:
        assert utils._is_probably_virtual_interface(name) is True

    @pytest.mark.parametrize(
        "name",
        [
            "en0",
            "en1",
            "en5",
            "eth0",
            "eth1",
            "eno1",
            "ens3",
            "enp3s0",
            "wlan0",
            "wlp2s0",
            "br0",
            "bond0",
            "Ethernet",
            "Ethernet 2",
            "Wi-Fi",
            "Local Area Connection* 10",
            "",
        ],
    )
    def test_these_may_be_the_network_of_the_computer(self, name: str) -> None:
        assert utils._is_probably_virtual_interface(name) is False

    def test_a_missing_name_is_not_virtual(self) -> None:
        assert utils._is_probably_virtual_interface(cast(Any, None)) is False


Line = tuple[int, str]


@pytest.fixture
def lines(monkeypatch: pytest.MonkeyPatch) -> list[Line]:
    """Every log line of the package as ``(level, text)``."""
    seen: list[Line] = []

    def record(
        self: EnhancedLogger, level: int, message: str, *args: Any, **_kwargs: Any
    ) -> None:
        seen.append((level, EnhancedLogger._render(message, args)))

    monkeypatch.setattr(EnhancedLogger, "log", record)
    return seen


class Host(MdnsMixin):
    """The part of ``WebFeedbackUI`` that the mDNS mixin reads and writes."""

    def __init__(self) -> None:
        self.host = "0.0.0.0"
        self.port = 8081
        self._mdns_zeroconf = None
        self._mdns_service_info = None
        self._mdns_hostname = None
        self._mdns_publish_ip = None
        self._mdns_thread = None

    def _get_mdns_config(self) -> dict[str, Any]:
        return {"enabled": True, "hostname": "ai.local", "service_name": "AIIA"}


class TestTheEmptyNetworkIsNotAnError:
    def test_no_address_means_retry_later_and_nothing_is_published(
        self, lines: list[Line]
    ) -> None:
        host = Host()
        with machine(SURGE_MAC_OFFLINE, route="198.18.0.1"):
            outcome = host._publish_mdns()

        assert outcome == "retry"
        assert host._mdns_zeroconf is None
        assert host._mdns_publish_ip is None

    def test_it_is_logged_below_error(self, lines: list[Line]) -> None:
        host = Host()
        with machine(SURGE_MAC_OFFLINE, route="198.18.0.1"):
            host._publish_mdns()

        assert lines, "the publisher should say why it publishes nothing"
        assert all(level < logging.WARNING for level, _text in lines), lines
        assert any("暂不发布" in text for _level, text in lines)

    def test_the_address_is_published_when_it_comes_back(
        self, lines: list[Line]
    ) -> None:
        host = Host()
        with machine(SURGE_MAC_OFFLINE, route="198.18.0.1"):
            assert host._publish_mdns() == "retry"

        class Zeroconf:
            def __init__(self) -> None:
                self.registered: list[Any] = []

            def register_service(self, info: Any, **_kwargs: Any) -> None:
                self.registered.append(info)

            def unregister_service(self, info: Any) -> None: ...

            def close(self) -> None: ...

        with (
            machine(SURGE_MAC_ONLINE, route="198.18.0.1"),
            patch("zeroconf.Zeroconf", Zeroconf),
        ):
            assert host._publish_mdns() == "published"

        assert host._mdns_publish_ip == "192.168.10.5"
