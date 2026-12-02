"""Record vectors for `web::guard`: who counts as this computer, and the guard of an open stream.

Sets:

- `this_computer`: `_client_is_on_this_computer` for a bind host, a client address, the facts that
  the hook keeps in `g`, the header names of the request and the network cards of the computer.
- `stream_guard`: `_open_stream_guard` for a bind host, a client, what the request showed, and a
  list of tokens that the setting goes through. Each answer is `may_continue()` after one change.
- `remote_clients`: `_remote_clients_need_token` for a bind host.

The cards are faked by replacing `psutil.net_if_addrs`, as in the recorder of `web::hosts`.
"""

from __future__ import annotations

import random
import socket
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import flask  # noqa: E402
import psutil  # noqa: E402

from ai_intervention_agent import web_ui_security  # noqa: E402
from ai_intervention_agent.web_ui_auth import session_cookie_value  # noqa: E402
from ai_intervention_agent.web_ui_routes.auth import AuthRoutesMixin  # noqa: E402

web_ui_security.logger = cast(
    "Any",
    SimpleNamespace(
        **{
            name: (lambda *args, **kwargs: None)
            for name in ("debug", "info", "warning", "warning_once", "error")
        }
    ),
)

FAKE_CARDS: list[str] = []


def fake_net_if_addrs() -> dict[str, list[Any]]:
    entries = []
    for address in FAKE_CARDS:
        family = socket.AF_INET6 if ":" in address else socket.AF_INET
        entries.append(SimpleNamespace(family=family, address=address))
    entries.append(SimpleNamespace(family=psutil.AF_LINK, address="aa:bb:cc:dd:ee:ff"))
    return {"en0": entries}


psutil.net_if_addrs = cast("Any", fake_net_if_addrs)

APP = flask.Flask("web_guard_recorder")

PORT = 8081


class Stub(AuthRoutesMixin):
    """The token wall mixin with a bind address and a token that the recorder changes."""

    def __init__(self, host: str, token: str) -> None:
        self.host = host
        self.port = PORT
        self.token = token

    def _configured_api_token(self) -> str:
        return self.token


HOSTS = [
    "127.0.0.1",
    "127.0.0.2",
    "localhost",
    "LOCALHOST",
    "::1",
    "[::1]",
    "0.0.0.0",
    "::",
    "[::]",
    "192.168.1.5",
    "10.0.0.7",
    "ai.local",
    "example.com",
    "",
    " ",
    "0",
    "0.0.0.0 ",
]

CARD_SETS: list[list[str]] = [
    [],
    ["192.168.1.5", "fe80::1%en0", "10.0.0.7", "127.0.0.1", "::1", "169.254.9.9"],
    ["192.168.1.5", "192.168.1.5", "fe80::1%en1", "fe80::1%en0"],
    ["fd00::5", "2001:db8::abcd", "::ffff:192.168.9.9"],
]

CLIENTS = [
    "",
    "127.0.0.1",
    "127.1.2.3",
    "::1",
    "::ffff:127.0.0.1",
    "192.168.1.5",
    "192.168.1.6",
    "10.0.0.7",
    "10.9.9.9",
    "fe80::1",
    "fe80::1%en0",
    "fd00::5",
    "2001:db8::abcd",
    "::ffff:192.168.9.9",
    "169.254.9.9",
    "8.8.8.8",
    "unknown",
    "junk",
    " 192.168.1.5 ",
]

HEADER_SETS: list[list[str]] = [
    [],
    ["Accept"],
    ["X-Forwarded-For"],
    ["x-forwarded-for"],
    ["X-FORWARDED-PROTO"],
    ["Forwarded"],
    ["X-Real-IP"],
    ["X-Real-Ip", "Accept"],
    ["X-Forwarded"],
    ["X-Forward-For"],
    ["Via"],
    ["X-Client-IP"],
    ["X-Original-Forwarded-For"],
    ["Accept", "Host", "Cookie"],
]

CONNECTIONS = [
    "",
    "127.0.0.1",
    "::1",
    "::ffff:127.0.0.1",
    "192.168.1.5",
    "10.0.0.7",
    "8.8.8.8",
]


def use_cards(cards: list[str]) -> None:
    FAKE_CARDS.clear()
    FAKE_CARDS.extend(cards)


def record_this_computer(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    combos = [
        (host, cards, client, HEADER_SETS[0], CONNECTIONS[0], False)
        for host in HOSTS
        for cards in CARD_SETS
        for client in CLIENTS
    ]
    for _ in range(2500):
        combos.append(
            (
                rng.choice(HOSTS),
                rng.choice(CARD_SETS),
                rng.choice(CLIENTS),
                rng.choice(HEADER_SETS),
                rng.choice(CONNECTIONS),
                rng.random() < 0.15,
            )
        )
    for host, cards, client, names, connection, hidden in combos:
        use_cards(cards)
        headers = dict.fromkeys(names, "x")
        with APP.test_request_context("/x", headers=headers):
            flask.g.visitor_is_hidden = hidden
            flask.g.connection_ip = connection
            out = Stub(host, "t" * 20)._client_is_on_this_computer(client)
        cases.append(
            {
                "host": host,
                "cards": cards,
                "client": client,
                "header_names": names,
                "connection_ip": connection,
                "visitor_is_hidden": hidden,
                "out": out,
            }
        )
    return cases


def record_stream_guard(rng: random.Random) -> list[dict[str, Any]]:
    tokens = [
        "0123456789abcdef-one",
        "0123456789abcdef-two",
        "short",
        "",
        "0123456789abcdef-one",
        "\u00e9" * 16,
        "0123456789abcdef-one",
    ]
    cases = []
    for _ in range(500):
        host = rng.choice(HOSTS)
        cards = rng.choice(CARD_SETS)
        client = rng.choice(CLIENTS)
        names = rng.choice(HEADER_SETS)
        connection = rng.choice(CONNECTIONS)
        hidden = rng.random() < 0.1
        start_token = rng.choice([*tokens[:2], ""])
        shows = rng.choice(
            ["header", "bearer", "cookie", "none", "wrong_header", "both"]
        )
        headers: dict[str, str] = {}
        header_value = rng.choice([start_token, tokens[1], "wrong", ""])
        cookie_token = rng.choice([start_token, tokens[1]])
        if shows == "header":
            headers["X-API-Token"] = header_value
        elif shows == "bearer":
            headers["Authorization"] = f"Bearer {header_value}"
        elif shows == "wrong_header":
            headers["X-API-Token"] = "wrong"
        if shows in ("cookie", "both"):
            cookie = session_cookie_value(cookie_token) if cookie_token else ""
            headers["Cookie"] = f"aiia_session_{PORT}={cookie}"
        if shows == "both":
            headers["X-API-Token"] = header_value
        use_cards(cards)
        changes = [rng.choice(tokens) for _ in range(rng.randint(1, 5))]
        stub = Stub(host, start_token)
        with APP.test_request_context(
            "/x", headers={**dict.fromkeys(names, "x"), **headers}
        ):
            flask.g.client_ip = client
            flask.g.visitor_is_hidden = hidden
            flask.g.connection_ip = connection
            guard = stub._open_stream_guard()
            checks: list[bool] | None = None
            if guard is not None:
                checks = [guard()]
                for token in changes:
                    stub.token = token
                    checks.append(guard())
        cases.append(
            {
                "host": host,
                "cards": cards,
                "client": client,
                "header_names": names,
                "connection_ip": connection,
                "visitor_is_hidden": hidden,
                "headers": headers,
                "start_token": start_token,
                "changes": changes,
                "out": checks,
            }
        )
    return cases


def record_remote_clients() -> list[dict[str, Any]]:
    return [
        {"host": host, "out": Stub(host, "")._remote_clients_need_token()}
        for host in HOSTS
    ]


def main() -> None:
    rng = random.Random(20260605)
    write_vectors(
        "web_guard",
        {
            "this_computer": record_this_computer(rng),
            "stream_guard": record_stream_guard(rng),
            "remote_clients": record_remote_clients(),
        },
    )


if __name__ == "__main__":
    main()
