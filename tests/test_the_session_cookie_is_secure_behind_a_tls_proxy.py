"""The session cookie gets ``Secure`` when a proxy on this computer ends TLS.

``request.is_secure`` only describes the last leg, from the proxy to the Web UI, and that leg is
plain HTTP. A proxy that ends TLS says so with ``X-Forwarded-Proto: https``. Before, the cookie of
such a visit had no ``Secure`` flag, so a browser would also send it over plain HTTP to the same
host name.

The header is believed the way ``X-Forwarded-For`` is: only from a proxy on this computer, only
while ``trusted_proxy_hops`` is 1 or more, and the entry that many places from the right. A device
that writes the header itself gets nothing from it.
"""

from __future__ import annotations

from typing import Any

import pytest

from ai_intervention_agent import web_ui_validators as validators
from tests.test_web_ui_token_wall import LAN, Wall, cookie_flags

PROXY = "127.0.0.1"
VISITOR = {"X-Forwarded-For": LAN}


def sign_in(wall: Wall, *, address: str, headers: dict[str, str]) -> Any:
    response = wall.sign_in(address=address, headers=headers)
    assert response.status_code == 200
    return response


def is_secure(wall: Wall, *, address: str, headers: dict[str, str]) -> bool:
    return "secure" in cookie_flags(sign_in(wall, address=address, headers=headers))


def with_hops(wall: Wall, hops: int) -> None:
    wall.ui.network_security_config = validators.validate_network_security_config(
        {
            "allowed_networks": ["127.0.0.0/8", "192.168.0.0/16"],
            "trusted_proxy_hops": hops,
        }
    )


@pytest.fixture
def wall(monkeypatch: pytest.MonkeyPatch) -> Wall:
    return Wall(monkeypatch)


class TestAProxyOnThisComputerThatEndsTls:
    def test_the_cookie_is_secure(self, wall: Wall) -> None:
        headers = {**VISITOR, "X-Forwarded-Proto": "https"}
        assert is_secure(wall, address=PROXY, headers=headers)

    @pytest.mark.parametrize("spelling", ["HTTPS", "Https", " https "])
    def test_the_spelling_of_the_word_does_not_matter(
        self, wall: Wall, spelling: str
    ) -> None:
        headers = {**VISITOR, "X-Forwarded-Proto": spelling}
        assert is_secure(wall, address=PROXY, headers=headers)

    def test_a_proxy_on_ipv6_loopback_counts_too(self, wall: Wall) -> None:
        headers = {**VISITOR, "X-Forwarded-Proto": "https"}
        assert is_secure(wall, address="::1", headers=headers)

    def test_the_other_flags_stay(self, wall: Wall) -> None:
        flags = cookie_flags(
            sign_in(
                wall,
                address=PROXY,
                headers={**VISITOR, "X-Forwarded-Proto": "https"},
            )
        )
        assert "httponly" in flags
        assert flags["samesite"] == "Lax"
        assert flags["path"] == "/"


class TestNoSecureFlagWithoutAReason:
    def test_a_plain_request_has_no_flag(self, wall: Wall) -> None:
        assert not is_secure(wall, address=LAN, headers={})

    def test_a_proxy_that_says_http_has_no_flag(self, wall: Wall) -> None:
        headers = {**VISITOR, "X-Forwarded-Proto": "http"}
        assert not is_secure(wall, address=PROXY, headers=headers)

    def test_a_proxy_that_says_nothing_about_the_protocol_has_no_flag(
        self, wall: Wall
    ) -> None:
        assert not is_secure(wall, address=PROXY, headers=VISITOR)

    @pytest.mark.parametrize("junk", ["", "httpss", "ssl", "on", "1", "https://x"])
    def test_a_word_that_is_not_https_has_no_flag(self, wall: Wall, junk: str) -> None:
        headers = {**VISITOR, "X-Forwarded-Proto": junk}
        assert not is_secure(wall, address=PROXY, headers=headers)

    def test_a_device_that_writes_the_header_itself_gets_nothing_from_it(
        self, wall: Wall
    ) -> None:
        headers = {"X-Forwarded-Proto": "https"}
        assert not is_secure(wall, address=LAN, headers=headers)

    def test_a_device_that_writes_both_headers_gets_nothing_either(
        self, wall: Wall
    ) -> None:
        headers = {**VISITOR, "X-Forwarded-Proto": "https"}
        assert not is_secure(wall, address=LAN, headers=headers)

    def test_zero_hops_do_not_believe_the_header(self, wall: Wall) -> None:
        with_hops(wall, 0)
        headers = {**VISITOR, "X-Forwarded-Proto": "https"}
        assert not is_secure(wall, address=PROXY, headers=headers)


class TestSeveralProxies:
    def test_one_hop_reads_the_entry_nearest_to_the_web_ui(self, wall: Wall) -> None:
        with_hops(wall, 1)
        assert is_secure(
            wall, address=PROXY, headers={**VISITOR, "X-Forwarded-Proto": "http, https"}
        )
        assert not is_secure(
            wall, address=PROXY, headers={**VISITOR, "X-Forwarded-Proto": "https, http"}
        )

    def test_two_hops_read_the_entry_before_it(self, wall: Wall) -> None:
        with_hops(wall, 2)
        headers = {
            "X-Forwarded-For": f"{LAN}, 10.0.0.2",
            "X-Forwarded-Proto": "https, http",
        }
        assert is_secure(wall, address=PROXY, headers=headers)

    def test_a_list_that_is_shorter_than_the_hops_uses_its_first_entry(
        self, wall: Wall
    ) -> None:
        with_hops(wall, 3)
        headers = {**VISITOR, "X-Forwarded-Proto": "https"}
        assert is_secure(wall, address=PROXY, headers=headers)

    def test_a_long_list_is_cut_from_the_right(self, wall: Wall) -> None:
        headers = {**VISITOR, "X-Forwarded-Proto": "https," * 5000 + "http"}
        assert not is_secure(wall, address=PROXY, headers=headers)


class TestTheDirectHttpsKeepsWorking:
    def test_a_connection_that_is_https_has_the_flag(self, wall: Wall) -> None:
        response = wall.sign_in(address=LAN, base_url="https://ai.local:19190")
        assert response.status_code == 200
        assert "secure" in cookie_flags(response)
