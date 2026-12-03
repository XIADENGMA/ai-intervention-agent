"""Record vectors for `resolve_external_base_url` and `suggest_lan_base_url` of `server_config.py`.

`GET /api/system/network-base-url-status` is built from the two. The config is faked: a stand-in
for `get_config()` hands out the three sections that a scenario holds, and the values are whatever
a hand-edited file can hold (numbers where text belongs, lists, nulls). The network is scripted
with the harness of the mDNS recorders: `psutil` and the route socket answer from a list of cards.
"""

from __future__ import annotations

import copy
import logging
import random
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from _mdns import Net, card  # noqa: E402

from ai_intervention_agent import server_config  # noqa: E402

HOSTS = [
    "127.0.0.1",
    "0.0.0.0",
    "::",
    "::1",
    "localhost",
    "LOCALHOST",
    "192.168.1.5",
    "10.0.0.2",
    "example.com",
    "",
    " ",
    "fe80::1",
    "2001:db8::1",
    "[::1]",
    "169.254.3.4",
    "ünï.example",
]

OWN_PORTS = [8080, 1, 80, 443, 8081, 65535, 0, -1]

CONFIG_PORTS: list[Any] = [
    8080,
    "9090",
    " 9090 ",
    "9_0",
    "abc",
    "",
    1.9,
    -2.5,
    None,
    True,
    False,
    [],
    {},
    "0x10",
    "١٢",
    "+7",
    "-7",
    "1e3",
    0,
    65535,
    70000,
]

OWN_EXTERNAL = [
    "",
    "",
    "",
    " ",
    "https://ui.example",
    "https://ui.example/",
    "http://ui.example//",
    " https://ui.example/a/ ",
    "HTTP://x",
    "ui.example",
    "ftp://x",
    "https://",
    "http://127.0.0.1:8080",
    "http://localhost:3000/",
    "https://[::1]:8443",
    "http://0.0.0.0:80",
]

CONFIG_EXTERNAL: list[Any] = [
    *OWN_EXTERNAL,
    5,
    0,
    None,
    [],
    ["x"],
    {"a": 1},
    True,
    False,
    1.5,
    "https://ui.example\t",
]

MDNS_ENABLED: list[Any] = [
    True,
    False,
    "auto",
    "true",
    "false",
    "off",
    "on",
    "1",
    "0",
    "yes",
    "no",
    "",
    None,
    1,
    0,
    2,
    "AUTO",
    " auto ",
    [],
    "enabled",
    1.0,
]

MDNS_HOSTNAMES: list[Any] = [
    "ai.local",
    "box",
    "ai",
    "AI.Local",
    " /box/ ",
    "",
    " ",
    None,
    5,
    "http://x.local",
    "a.b.c",
    "ai local",
    "ünï",
    "box.local.",
    "/",
    "a/b",
    "x" * 70,
    [],
    True,
    "-bad-",
    "a_b",
]

BINDS: list[Any] = [
    "127.0.0.1",
    "0.0.0.0",
    "192.168.1.9",
    "::",
    "",
    " ",
    "10.0.0.5",
    "localhost",
    "bad",
    5,
    None,
    ["a"],
    "169.254.1.1",
    "256.1.1.1",
    "::ffff:192.168.1.9",
]


def fake_config(sections: dict[str, dict[str, Any]]) -> SimpleNamespace:
    def get_section(name: str) -> dict[str, Any]:
        return copy.deepcopy(sections.get(name, {}))

    return SimpleNamespace(get_section=get_section)


def pick(rng: random.Random, values: list[Any], absent: float) -> tuple[bool, Any]:
    """Whether the key is there, and its value."""
    if rng.random() < absent:
        return False, None
    return True, rng.choice(values)


def sections_of(rng: random.Random) -> dict[str, dict[str, Any]]:
    web_ui: dict[str, Any] = {}
    for key, values, absent in [
        ("external_base_url", CONFIG_EXTERNAL, 0.55),
        ("host", HOSTS, 0.5),
        ("port", CONFIG_PORTS, 0.5),
    ]:
        present, value = pick(rng, values, absent)
        if present:
            web_ui[key] = value
    mdns: dict[str, Any] = {}
    for key, values, absent in [
        ("enabled", MDNS_ENABLED, 0.3),
        ("hostname", MDNS_HOSTNAMES, 0.3),
    ]:
        present, value = pick(rng, values, absent)
        if present:
            mdns[key] = value
    netsec: dict[str, Any] = {}
    present, value = pick(rng, BINDS, 0.4)
    if present:
        netsec["bind_interface"] = value
    return {"web_ui": web_ui, "mdns": mdns, "network_security": netsec}


def resolve_cases() -> list[dict[str, Any]]:
    rng = random.Random(15)
    cases = []
    for _ in range(2200):
        sections = sections_of(rng)
        own: dict[str, Any] | None = None
        if rng.random() < 0.7:
            own = {
                "host": rng.choice(HOSTS),
                "port": rng.choice(OWN_PORTS),
                "external_base_url": rng.choice(OWN_EXTERNAL),
            }
        for_external_use = rng.random() < 0.5
        web_ui_config = (
            None if own is None else server_config.WebUIConfig.model_construct(**own)
        )
        with mock.patch.object(
            server_config, "get_config", lambda s=sections: fake_config(s)
        ):
            answer = server_config.resolve_external_base_url(
                web_ui_config, for_external_use=for_external_use
            )
        cases.append(
            {
                "in": {
                    "own": own,
                    "sections": sections,
                    "for_external_use": for_external_use,
                },
                "out": answer,
            }
        )
    return cases


NETWORKS: list[dict[str, Any]] = [
    {"cards": [], "route": None},
    {"cards": [], "route": "192.168.5.5"},
    {"cards": [card("eth0", "192.168.1.9")], "route": None},
    {"cards": [card("eth0", "192.168.1.9")], "route": "192.168.1.9"},
    {
        "cards": [
            card("lo", "127.0.0.1"),
            card("eth0", "10.0.0.5"),
            card("docker0", "172.17.0.1"),
        ],
        "route": None,
    },
    {
        "cards": [
            card("lo", "127.0.0.1"),
            card("eth0", "10.0.0.5"),
            card("docker0", "172.17.0.1"),
        ],
        "route": "172.17.0.1",
    },
    {"cards": [card("utun3", "10.8.0.2")], "route": "10.8.0.2"},
    {"cards": [card("en0", "192.168.1.9", isup=False)], "route": "192.168.1.9"},
    {"cards": [card("en0", "169.254.1.1")], "route": None},
    {
        "cards": [card("br-123", "172.18.0.1"), card("eth0", "192.168.5.5")],
        "route": "192.168.5.5",
    },
    {
        "cards": [card("eth0", "192.168.1.9", "10.1.1.1"), card("eth1", "10.0.0.7")],
        "route": "8.8.4.4",
    },
    {"cards": [card("eth0", "192.168.1.9", isup=None)], "route": None},
]

SUGGEST_PORTS = [0, 1, 80, 8080, 65535, 65536, -5, 99999]


def suggest_cases() -> list[dict[str, Any]]:
    rng = random.Random(16)
    cases = []
    for _ in range(600):
        web_ui: dict[str, Any] = {}
        present, host = pick(rng, HOSTS, 0.5)
        if present:
            web_ui["host"] = host
        netsec: dict[str, Any] = {}
        present, bind = pick(rng, BINDS, 0.4)
        if present:
            netsec["bind_interface"] = bind
        sections = {"web_ui": web_ui, "mdns": {}, "network_security": netsec}
        network = rng.choice(NETWORKS)
        port = rng.choice(SUGGEST_PORTS)
        net = Net(copy.deepcopy(network["cards"]), network["route"])
        with (
            mock.patch.object(
                server_config, "get_config", lambda s=sections: fake_config(s)
            ),
            net.installed(),
        ):
            answer = server_config.suggest_lan_base_url(port)
        cases.append(
            {
                "in": {"port": port, "sections": sections, "network": network},
                "out": answer,
            }
        )
    return cases


def main() -> None:
    write_vectors(
        "system_host_base_url",
        {"resolve": resolve_cases(), "suggest": suggest_cases()},
    )


if __name__ == "__main__":
    main()
