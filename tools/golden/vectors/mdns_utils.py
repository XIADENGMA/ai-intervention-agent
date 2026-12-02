"""Record vectors for the pure parts of the mDNS slice (`web_ui_mdns_utils.py`).

The sets: the three setting readers, the rules for interface names, the default route check,
the choice of the address to publish over scripted interface tables, the record that zeroconf
builds for the published service, and `repr` of text, which the log lines use.
"""

from __future__ import annotations

import ipaddress
import random
import socket
import sys
import unicodedata
from collections.abc import Callable
from pathlib import Path
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import (
    case_mix,
    isolate_config,
    padded,
    ranges,
    tricky_strings,
    write_vectors,
)

isolate_config()

from _mdns import Net, card, fake_socket, record_json  # noqa: E402
from zeroconf import ServiceInfo  # noqa: E402

from ai_intervention_agent import web_ui_mdns_utils as utils  # noqa: E402

ON_WORDS = ["true", "1", "yes", "on", "enabled"]
OFF_WORDS = ["false", "0", "no", "off", "disabled"]


def setting_values(rng: random.Random) -> list[Any]:
    """Inputs for `mdns.enabled` and `mdns.auto_refresh`: every JSON type, every word."""
    values: list[Any] = [
        True,
        False,
        None,
        0,
        1,
        2,
        -1,
        10,
        0.0,
        1.0,
        0.5,
        -0.0,
        1e22,
        "",
        " ",
        "auto",
        "AUTO",
        "Auto",
        "none",
        "None",
        "null",
        "maybe",
        "2",
        "10",
        "-1",
        "0.0",
        "1.0",
        "tru",
        "truee",
        "yess",
        "of",
        "offf",
        "on\n",
        "\u00a0on\u00a0",
        "\u3000off\u3000",
        "\uff4f\uff4e",
        "\uff2f\uff26\uff26",
        "oN",
        "ON",
        "oFf",
        [],
        [True],
        ["on"],
        [0],
        [[]],
        {},
        {"enabled": True},
    ]
    for word in [*ON_WORDS, *OFF_WORDS]:
        values.extend([word, word.upper(), word.capitalize()])
        values.extend(padded(rng, case_mix(rng, word)) for _ in range(4))
    values.extend(tricky_strings(31, 100))
    return values


def hostname_values(rng: random.Random) -> list[Any]:
    """Inputs for `mdns.hostname`: text of every shape and everything that is not text."""
    values: list[Any] = [
        None,
        True,
        False,
        0,
        1,
        1.5,
        [],
        ["ai.local"],
        {},
        {"hostname": "ai.local"},
        "",
        " ",
        ".",
        "..",
        "...",
        ".local",
        "ai",
        "AI",
        "ai.local",
        "AI.LOCAL",
        "ai.local.",
        "ai.local..",
        "ai.",
        "a.b.c",
        "a.b.c.",
        " ai ",
        "\tai.local\n",
        "\u3000ai\u3000",
        "my host",
        "mac.local",
        "x" * 70,
        "\u00e9.local",
        "\u4e2d\u6587",
        "ai.local\x00",
        "ai\x85",
    ]
    values.extend(
        padded(rng, rng.choice(["ai", "ai.local", "box.", "a.b"])) for _ in range(20)
    )
    values.extend(tricky_strings(33, 60))
    return values


def interface_names(rng: random.Random) -> list[str]:
    """Interface names of real systems, then names built to sit on the edge of each rule."""
    names = [
        "",
        " ",
        "lo",
        "lo0",
        "lo1",
        "lo12",
        "LO0",
        "Lo",
        "lo0\n",
        "lo\n",
        "lo\n\n",
        "lo0 ",
        "lo\u0663",
        "lo\u0663\n",
        "loop",
        "lo0x",
        "lol",
        "slo0",
        "Loopback Pseudo-Interface 1",
        "en0",
        "en1",
        "en",
        "eth0",
        "eth1",
        "enp3s0",
        "ens33",
        "wlan0",
        "wl0",
        "wlp2s0",
        "Wi-Fi",
        "Wi-Fi 2",
        "WiFi",
        "wifi0",
        "Ethernet",
        "Ethernet 2",
        "Local Area Connection",
        "docker0",
        "docker_gwbridge",
        "br-1a2b3c",
        "br0",
        "veth1a2b",
        "virbr0",
        "vmnet1",
        "vmnet8",
        "cni0",
        "flannel.1",
        "lxcbr0",
        "lxdbr0",
        "incusbr0",
        "podman0",
        "podman1",
        "vboxnet0",
        "cali1234",
        "kube-ipvs0",
        "kube-bridge",
        "bridge0",
        "bridge100",
        "vmenet0",
        "vnic0",
        "vEthernet (External)",
        "vEthernet (Default Switch)",
        "VMware Network Adapter VMnet1",
        "VirtualBox Host-Only Network",
        "utun0",
        "utun4",
        "tun0",
        "tap0",
        "wg0",
        "wg-quick",
        "tailscale0",
        "Tailscale",
        "zt5u4abc",
        "ZeroTier One [8056c2e21c000001]",
        "zerotier0",
        "ppp0",
        "ipsec0",
        "vpn",
        "VPN - Work",
        "awdl0",
        "awdl",
        "llw0",
        "anpi0",
        "anpi1",
        "ap1",
        "ap",
        "gif0",
        "stf0",
        "pdp_ip0",
        "pdp_ip12",
        "xhc0",
        "xhc20",
        "AWDL0",
        "awdl0\n",
        "awdl0x",
        "apple",
        "apx",
        "gift",
        "stuff",
        "tunnel",
        "attach",
        "wgx",
        "ewg",
        "tapestry",
        "dockerx",
        "mydocker0",
        "br",
        "br_0",
        "EN0",
        "ETH0",
        "Wlan0",
        "\u0130stanbul",
        "K\u212a",
        "\u212aube0",
        "\u03a3",
        "\u00df",
        "\u4e2d\u6587",
    ]
    prefixes = list(utils._BRIDGE_NAME_PREFIXES) + list(utils._PRIMARY_NAME_PREFIXES)
    tokens = list(utils._TUNNEL_NAME_TOKENS)
    system = ["awdl", "llw", "anpi", "ap", "gif", "stf", "pdp_ip", "xhc", "lo"]
    junk = ["", "x", "my-", " ", "_", "0", "\u00e9", "\u4e2d"]
    suffixes = ["", "0", "1", "42", "\n", "\n\n", "x", "-1", "\u0663", " ", "0\n", "a0"]
    for _ in range(900):
        base = rng.choice(prefixes + tokens + system)
        kind = rng.randrange(5)
        if kind == 0:
            name = base + rng.choice(suffixes)
        elif kind == 1:
            name = rng.choice(junk) + base + rng.choice(suffixes)
        elif kind == 2:
            name = rng.choice(junk) + case_mix(rng, base) + rng.choice(suffixes)
        elif kind == 3:
            name = case_mix(rng, base) + rng.choice(suffixes)
        else:
            name = base[: rng.randint(0, len(base))] + rng.choice(suffixes)
        names.append(name)
    names.extend(tricky_strings(34, 200, max_len=10))
    return names


def route_cases() -> list[dict[str, Any]]:
    """What `_get_default_route_ipv4` answers for each address the system reports."""
    addresses = [
        "192.168.1.5",
        "10.0.0.2",
        "172.16.9.9",
        "8.8.8.8",
        "100.64.0.1",
        "198.18.0.1",
        "127.0.0.1",
        "127.5.5.5",
        "169.254.9.9",
        "169.254.0.1",
        "0.0.0.0",
        "255.255.255.255",
        "::1",
        "fe80::1",
        "2001:db8::1",
        "::",
        "::ffff:192.168.1.5",
    ]
    cases = []
    for ip in addresses:
        cases.append({"reported": ip, "out": run_route(ip)})
    cases.append({"reported": None, "out": run_route(None)})
    return cases


def run_route(reported: str | None) -> str | None:
    """Run the real function with a socket that reports `reported`, or that cannot connect."""
    with patch.object(utils, "socket", fake_socket(lambda: reported)):
        return utils._get_default_route_ipv4()


PRIVATE = [
    "192.168.1.10",
    "192.168.1.11",
    "192.168.50.2",
    "10.0.0.5",
    "10.20.30.40",
    "172.16.5.4",
    "172.31.255.1",
]
PUBLIC = ["8.8.4.4", "1.1.1.1", "9.9.9.9", "203.0.113.7", "172.32.0.1", "172.15.0.1"]
SPECIAL = [
    "198.18.0.1",
    "198.19.255.254",
    "198.20.0.1",
    "198.17.255.255",
    "169.254.12.3",
    "127.0.0.1",
    "127.1.2.3",
    "0.0.0.0",
    "100.64.0.2",
    "100.100.100.100",
    "192.0.0.9",
    "192.0.0.10",
    "192.0.0.170",
    "192.0.0.8",
    "192.0.0.171",
    "192.0.2.5",
    "192.88.99.1",
    "255.255.255.255",
    "240.0.0.1",
    "224.0.0.1",
]
JUNK = [
    "",
    "abc",
    "1.2.3",
    "01.2.3.4",
    "1.02.3.4",
    "256.0.0.1",
    "1.2.3.4.5",
    "1.2.3.4/24",
    " 1.2.3.4",
    "1.2.3.4 ",
    "1.2.3.4\n",
    "\u0661.\u0662.\u0663.\u0664",
    "1..3.4",
    ".1.2.3",
    "1.2.3.",
    "0x1.2.3.4",
    "+1.2.3.4",
    "1.2.3.-4",
    "1.2.3.4a",
]
IPV6 = ["fe80::1%en0", "2001:db8::1", "::1", "fd00::5", "::ffff:192.168.1.5", "::"]
CARD_NAMES = [
    "en0",
    "en1",
    "en5",
    "eth0",
    "eth1",
    "wlan0",
    "wl0",
    "Wi-Fi",
    "WiFi",
    "Ethernet",
    "Local Area Connection",
    "enp3s0",
    "ens33",
    "lo",
    "lo0",
    "docker0",
    "br-1a2b",
    "bridge100",
    "veth9",
    "virbr0",
    "vmnet8",
    "utun3",
    "tun0",
    "wg0",
    "tailscale0",
    "awdl0",
    "llw0",
    "ap1",
    "gif0",
    "vEthernet (External)",
    "vEthernet (Default Switch)",
    "VMware Network Adapter VMnet1",
    "Loopback Pseudo-Interface 1",
    "xhc20",
    "pdp_ip0",
    "podman0",
    "kube-ipvs0",
]


def canonical_ipv4(text: str) -> bool:
    """Whether a socket could report `text` as its local IPv4 address."""
    try:
        return str(ipaddress.IPv4Address(text)) == text
    except ValueError:
        return False


def random_card(rng: random.Random, name: str) -> dict[str, Any]:
    addresses: list[dict[str, str]] = []
    for _ in range(rng.choice([0, 1, 1, 1, 2, 3])):
        roll = rng.random()
        if roll < 0.55:
            pool = rng.choice([PRIVATE, PRIVATE, PUBLIC, SPECIAL])
            addresses.append({"family": "inet", "address": rng.choice(pool)})
        elif roll < 0.7:
            addresses.append({"family": "inet6", "address": rng.choice(IPV6)})
        elif roll < 0.8:
            addresses.append({"family": "link", "address": "aa:bb:cc:dd:ee:ff"})
        elif roll < 0.9:
            addresses.append({"family": "inet", "address": rng.choice(JUNK)})
        else:
            addresses.append({"family": "inet", "address": rng.choice(IPV6)})
    isup: bool | None = rng.choice([True, True, True, True, False, None])
    return {"name": name, "isup": isup, "addresses": addresses}


def random_cards(rng: random.Random) -> list[dict[str, Any]]:
    count = rng.randint(0, 6)
    names = rng.sample(CARD_NAMES, count)
    return [random_card(rng, name) for name in names]


def detect_case(
    cards: list[dict[str, Any]],
    route: str | None,
    bind: str,
    fail_from: int | None,
) -> dict[str, Any]:
    """Each call runs on a fresh network, so the read count starts from zero for it.

    `route` is the local address of the socket, so the real route check runs on it.
    """

    def run(call: Callable[[], Any]) -> dict[str, Any]:
        net = Net(cards, route, fail_from)
        with net.installed():
            out = call()
        return {"out": out, "calls": net.log}

    return {
        "cards": cards,
        "route": route,
        "bind": bind,
        "fail_from": fail_from,
        "physical": run(lambda: utils._list_non_loopback_ipv4(prefer_physical=True)),
        "everything": run(lambda: utils._list_non_loopback_ipv4(prefer_physical=False)),
        "addresses": run(lambda: list(utils.network_addresses())),
        "detect": run(lambda: utils.detect_best_publish_ipv4(bind)),
    }


def detect_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    lan = [
        card("lo0", "127.0.0.1"),
        card("en0", "192.168.1.10"),
        card("utun4", "198.18.0.1"),
        card("bridge100", "192.168.64.1"),
    ]
    hand_written: list[tuple[list[dict[str, Any]], str | None, str]] = [
        (lan, "192.168.1.10", "0.0.0.0"),
        (lan, "198.18.0.1", "0.0.0.0"),
        (lan, None, "0.0.0.0"),
        (lan, "192.168.64.1", "0.0.0.0"),
        (lan, "192.168.1.10", "192.168.1.77"),
        (lan, "192.168.1.10", "127.0.0.1"),
        (lan, "192.168.1.10", "::"),
        ([], None, "0.0.0.0"),
        ([], "192.168.1.10", "0.0.0.0"),
        ([card("lo", "127.0.0.1")], "192.168.1.10", "0.0.0.0"),
        ([card("utun3", "198.18.0.1")], "198.18.0.1", "0.0.0.0"),
        ([card("en0", "169.254.7.7")], "169.254.7.7", "0.0.0.0"),
        (
            [card("vEthernet (External)", "172.20.0.5"), card("lo", "127.0.0.1")],
            "172.20.0.5",
            "0.0.0.0",
        ),
        (
            [card("vEthernet (External)", "172.20.0.5"), card("lo", "127.0.0.1")],
            "10.9.9.9",
            "0.0.0.0",
        ),
        (
            [
                card("eth0", "10.0.0.5"),
                card("docker0", "172.17.0.1"),
                card("wg0", "10.8.0.2"),
            ],
            "10.0.0.5",
            "0.0.0.0",
        ),
        (
            [card("eth0", "10.0.0.5", "192.168.1.10"), card("eth1", "10.0.0.4")],
            None,
            "0.0.0.0",
        ),
        (
            [card("en1", "8.8.4.4"), card("en0", "172.16.0.4")],
            None,
            "0.0.0.0",
        ),
        (
            [card("Wi-Fi", "192.168.1.10", isup=False), card("Ethernet", "10.1.1.1")],
            "192.168.1.10",
            "0.0.0.0",
        ),
        ([card("en0", "192.168.1.10", isup=None)], None, "0.0.0.0"),
    ]
    for cards, route, bind in hand_written:
        for fail_from in (None, 1, 2, 3):
            cases.append(detect_case(cards, route, bind, fail_from))

    binds = [
        "0.0.0.0",
        "0.0.0.0",
        "0.0.0.0",
        "127.0.0.1",
        "localhost",
        "::",
        "::1",
        "[::1]",
        "",
        "abc",
        "192.168.1.77",
        "10.0.0.5",
        "8.8.8.8",
        "169.254.1.1",
        "127.9.9.9",
        "198.18.0.9",
        " 192.168.1.5",
        "192.168.1.5 ",
        "01.2.3.4",
        "1.2.3.4/24",
        "fe80::1",
        "192.168.1.5\n",
    ]
    for _ in range(420):
        cards = random_cards(rng)
        candidates = [
            a["address"]
            for entry in cards
            for a in entry["addresses"]
            if a["family"] == "inet" and canonical_ipv4(a["address"])
        ]
        route = rng.choice(
            [
                None,
                None,
                *rng.sample(candidates, min(2, len(candidates))),
                *SPECIAL[:2],
                "10.77.0.1",
            ]
        )
        fail_from = rng.choice([None] * 6 + [1, 2, 3, 4])
        cases.append(detect_case(cards, route, rng.choice(binds), fail_from))
    return cases


def build_record(
    service_name: str, hostname: str, publish_ip: str, port: int
) -> dict[str, Any] | None:
    """What `_publish_mdns` builds. `None` for an address that inet_aton reads loosely."""
    try:
        socket.inet_aton(publish_ip)
    except (OSError, ValueError):
        pass
    else:
        try:
            parts = publish_ip.split(".")
            strict = len(parts) == 4 and all(
                p.isascii()
                and p.isdigit()
                and len(p) <= 3
                and int(p) <= 255
                and (p == "0" or not p.startswith("0"))
                for p in parts
            )
        except ValueError:
            strict = False
        if not strict:
            return None
    try:
        info = ServiceInfo(
            utils.MDNS_SERVICE_TYPE_HTTP,
            f"{service_name}.{utils.MDNS_SERVICE_TYPE_HTTP}",
            addresses=[socket.inet_aton(publish_ip)],
            port=port,
            properties={"path": "/", "hostname": hostname, "publish_ip": publish_ip},
            server=f"{hostname}.",
        )
    except Exception as exc:
        return {"error": str(exc)}
    return {"record": record_json(info)}


def record_cases(rng: random.Random) -> list[dict[str, Any]]:
    names = [
        "AI Intervention Agent",
        "x",
        "a b",
        "a.b",
        "a.b.c",
        "a._sub",
        "._sub",
        "a._sub._sub",
        "x._sub.y",
        ".",
        "..",
        ".a",
        "a.",
        "a..b",
        "\u00e9" * 31 + "a",
        "\u00e9" * 32,
        "a" * 63,
        "a" * 64,
        "a" * 62 + "\u00e9",
        "\u4e2d" * 21,
        "\u4e2d" * 22,
        "a" * 100,
        "a" * 238,
        "a" * 239,
        "a" * 240,
        "a" * 256,
        "a" * 257,
        "\u00e9" * 128,
        "\u4e2d" * 240,
        ("a" * 64) + "._sub",
        ("a" * 10) + "._sub",
        "a." * 40 + "b",
        "\x00",
        "a\x00b",
        "\x1f",
        "\x7f",
        "a\nb",
        "a\tb",
        "\x80",
        "\x85",
        "\U0001f600" * 15,
        "\U0001f600" * 16,
        "\u0130" * 30,
        *tricky_strings(35, 80, max_len=12),
    ]
    hostnames = [
        "ai.local",
        "ai-mymac.local",
        "x" * 60 + ".local",
        "x" * 240 + ".local",
        "h" * 246,
        "h" * 247,
        "\u00e9" * 123,
        "\u00e9" * 123 + "x",
        "a",
        ".",
        "box.example.com",
        "",
        "AI.LOCAL",
        "a b.local",
        *tricky_strings(36, 25, max_len=10),
    ]
    ips = [
        "192.168.1.10",
        "10.0.0.5",
        "0.0.0.0",
        "255.255.255.255",
        "127.0.0.1",
        "1.2.3",
        "01.2.3.4",
        "1.2.3.4\x00",
        "\x001.2.3.4",
        "1.2.3.4\n",
        "010.1.1.1",
        "0x7f.1",
        "127.1",
        "1",
        *JUNK,
        *IPV6,
        "a" * 300,
    ]
    ports = [8081, 0, 1, 80, 65535]
    base = ("AI Intervention Agent", "ai.local", "192.168.1.10", 8081)
    combos: list[tuple[str, str, str, int]] = []
    combos.extend((n, base[1], base[2], base[3]) for n in names)
    combos.extend((base[0], h, base[2], base[3]) for h in hostnames)
    combos.extend((base[0], base[1], ip, base[3]) for ip in ips)
    combos.extend((base[0], base[1], base[2], p) for p in ports)
    for _ in range(400):
        combos.append(
            (
                rng.choice(names),
                rng.choice(hostnames),
                rng.choice(ips),
                rng.choice(ports),
            )
        )
    cases = []
    for service_name, hostname, publish_ip, port in combos:
        out = build_record(service_name, hostname, publish_ip, port)
        if out is None:
            continue
        cases.append(
            {
                "service_name": service_name,
                "hostname": hostname,
                "publish_ip": publish_ip,
                "port": port,
                **out,
            }
        )
    return cases


def repr_strings(rng: random.Random) -> list[str]:
    strings = [
        "",
        "plain",
        "it's",
        'say "hi"',
        "both ' and \"",
        "\\",
        "back\\slash",
        "tab\there",
        "nl\n",
        "cr\r",
        "\x00",
        "\x1b[0m",
        "\x7f",
        "\x85",
        "\xa0",
        "\xad",
        "\u200b",
        "\u2028",
        "\ufeff",
        "\ue000",
        "\u0378",
        "\u00e9",
        "e\u0301",
        "\u4e2d\u6587",
        "\U0001f600",
        "\U0010ffff",
        "\U000e0001",
        "AI Intervention Agent",
        "192.168.1.10",
        "'",
        '"',
        "'\"",
        "\"'",
        "\\'",
    ]
    strings.extend(tricky_strings(37, 300, max_len=12))
    quotes = ["'", '"', "\\", "\n", "x", "\u00e9", "\x00"]
    for _ in range(200):
        strings.append("".join(rng.choice(quotes) for _ in range(rng.randint(1, 8))))
    return strings


rng = random.Random(1010)
data: dict[str, Any] = {}
data["unidata_version"] = unicodedata.unidata_version
data["constants"] = {
    name: getattr(utils, name)
    for name in (
        "MDNS_DEFAULT_HOSTNAME",
        "MDNS_SERVICE_TYPE_HTTP",
        "MDNS_WATCH_INTERVAL_SECONDS",
        "MDNS_FROZEN_GAP_SECONDS",
        "MDNS_MIN_REFRESH_SPACING_SECONDS",
        "MDNS_RETRY_FIRST_SECONDS",
        "MDNS_RETRY_MAX_SECONDS",
        "MDNS_QUIET_AFTER_FAILURES",
    )
}

values = setting_values(rng)
hosts = [
    "0.0.0.0",
    "127.0.0.1",
    "localhost",
    "LOCALHOST",
    "::1",
    "[::1]",
    " ::1 ",
    " 127.0.0.1\n",
    "127.0.0.2",
    "::",
    "192.168.1.5",
    "",
    " ",
    "ai.local",
    "[::1",
    "\u3000localhost\u3000",
    *tricky_strings(32, 8),
]
data["enabled"] = []
for value in values:
    for host in ("0.0.0.0", "127.0.0.1", *rng.sample(hosts, 6)):
        data["enabled"].append(
            {"value": value, "host": host, "out": utils.mdns_enabled(value, host)}
        )
data["auto_refresh"] = [
    {"value": value, "out": utils.mdns_auto_refresh(value)} for value in values
]
data["hostname"] = [
    {"value": value, "out": utils.normalize_mdns_hostname(value)}
    for value in hostname_values(rng)
]

names = interface_names(rng)
data["interface_names"] = [
    {
        "name": name,
        "tunnel_or_system": utils._is_tunnel_or_system_interface(name),
        "virtual": utils._is_probably_virtual_interface(name),
        "primary": utils._is_primary_interface(name),
    }
    for name in names
]

data["route"] = route_cases()
data["detect"] = detect_cases(rng)
data["records"] = record_cases(rng)

all_code_points = range(0x110000)
data["repr_strings"] = [{"value": s, "out": repr(s)} for s in repr_strings(rng)]
data["repr_nonprintable"] = ranges(
    [cp for cp in all_code_points if not chr(cp).isprintable()]
)
data["repr_unassigned"] = ranges(
    [cp for cp in all_code_points if unicodedata.category(chr(cp)) == "Cn"]
)

write_vectors("mdns_utils", data)
