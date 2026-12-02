"""Shared by the mDNS recorders: a scripted network, a recording logger, a record as JSON.

Import this module after `isolate_config()`. It does not import the Python baseline when it
loads, so that the config file is already out of the way when the baseline loads.
"""

from __future__ import annotations

import socket
from collections.abc import Callable, Generator
from contextlib import contextmanager
from types import SimpleNamespace
from typing import Any
from unittest.mock import patch

import psutil

FAMILIES = {
    "inet": socket.AF_INET,
    "inet6": socket.AF_INET6,
    "link": psutil.AF_LINK,
}


def card(name: str, *addresses: str, isup: bool | None = True) -> dict[str, Any]:
    """A network card with IPv4 addresses, in the form the recorders store."""
    return {
        "name": name,
        "isup": isup,
        "addresses": [{"family": "inet", "address": address} for address in addresses],
    }


def fake_socket(
    reported: Callable[[], str | None], log: list[str] | None = None
) -> SimpleNamespace:
    """A `socket` module whose UDP socket has `reported()` as its local address after `connect`.

    With `None` the connect fails, like a computer without a route. Each connect adds `route`
    to `log`: the route lookup is the one place where the code under test touches a socket.
    """

    class Sock:
        def __enter__(self) -> Sock:
            return self

        def __exit__(self, *_exc: object) -> bool:
            return False

        def connect(self, address: tuple[str, int]) -> None:
            assert address == ("8.8.8.8", 80), address
            if log is not None:
                log.append("route")
            if reported() is None:
                raise OSError("Network is unreachable")

        def getsockname(self) -> tuple[str, int]:
            return (reported() or "", 54321)

    return SimpleNamespace(
        AF_INET=socket.AF_INET,
        SOCK_DGRAM=socket.SOCK_DGRAM,
        socket=lambda *_args: Sock(),
    )


class Net:
    """The cards and the route that the code under test sees. A script may change them.

    `log` has one `cards` per read of the card list and one `route` per route lookup. Reads
    fail from the `fail_from`-th one on, like a system whose list stops working.
    """

    def __init__(
        self,
        cards: list[dict[str, Any]],
        route: str | None,
        fail_from: int | None = None,
    ) -> None:
        self.cards = cards
        self.route = route
        self.fail_from = fail_from
        self.reads = 0
        self.log: list[str] = []

    def net_if_addrs(self) -> dict[str, list[Any]]:
        self.reads += 1
        self.log.append("cards")
        if self.fail_from is not None and self.reads >= self.fail_from:
            raise OSError("the interface list cannot be read")
        return {
            entry["name"]: [
                SimpleNamespace(family=FAMILIES[a["family"]], address=a["address"])
                for a in entry["addresses"]
            ]
            for entry in self.cards
        }

    def net_if_stats(self) -> dict[str, Any]:
        return {
            entry["name"]: SimpleNamespace(isup=entry["isup"])
            for entry in self.cards
            if entry["isup"] is not None
        }

    @contextmanager
    def installed(self) -> Generator[Net, None, None]:
        """Make `psutil` and the route socket of the baseline answer from this network."""
        from ai_intervention_agent import web_ui_mdns_utils as utils

        with (
            patch.object(psutil, "net_if_addrs", self.net_if_addrs),
            patch.object(psutil, "net_if_stats", self.net_if_stats),
            patch.object(utils, "socket", fake_socket(lambda: self.route, self.log)),
        ):
            yield self


class Lines:
    """What the code under test writes to its logger. The real logger is replaced for the run.

    The real logger drops a line that repeats within five seconds, and a recorder that fails ten
    times in a row repeats it. Lines go to `sink(level, text)` when there is one, else to `lines`.
    """

    def __init__(self, sink: Callable[[str, str], None] | None = None) -> None:
        self.lines: list[list[str]] = []
        self._sink = sink

    def _add(self, level: str, text: str) -> None:
        if self._sink is not None:
            self._sink(level, text)
        else:
            self.lines.append([level, text])

    def debug(self, text: str, *_args: Any, **_kwargs: Any) -> None:
        self._add("debug", text)

    def info(self, text: str, *_args: Any, **_kwargs: Any) -> None:
        self._add("info", text)

    def warning(self, text: str, *_args: Any, **_kwargs: Any) -> None:
        self._add("warning", text)

    def error(self, text: str, *_args: Any, **_kwargs: Any) -> None:
        self._add("error", text)


def record_json(info: Any) -> dict[str, Any]:
    """What a `zeroconf.ServiceInfo` publishes, in a form that survives JSON."""
    return {
        "type": info.type,
        "name": info.name,
        "server": info.server,
        "port": info.port,
        "addresses": [socket.inet_ntoa(a) for a in info.addresses],
        "properties": [
            [k.decode(), None if v is None else v.decode()]
            for k, v in (info.properties or {}).items()
        ],
        "text": info.text.hex(),
    }
