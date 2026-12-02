"""Record vectors for `web::net`: Python's `ipaddress` rules as the access list uses them.

Four sets. `addresses` feeds text to `ip_address` and writes its properties. `networks` feeds
text to `ip_network(strict=False)`. `contains` asks `address in network` for pairs. `canonical`
runs `_canonical_ip_entry`, which the access list uses to write its entries.
"""

from __future__ import annotations

import random
import sys
from ipaddress import (
    IPv4Address,
    IPv6Address,
    ip_address,
    ip_network,
)
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent.web_ui_validators import _canonical_ip_entry  # noqa: E402

V4_TEXTS = [
    "0.0.0.0",
    "255.255.255.255",
    "127.0.0.1",
    "127.255.255.255",
    "128.0.0.1",
    "10.0.0.1",
    "192.168.1.5",
    "224.0.0.1",
    "239.255.255.255",
    "240.0.0.1",
    "1.2.3.4",
    "01.2.3.4",
    "1.02.3.4",
    "1.2.3.04",
    "00.0.0.0",
    "0.0.0.00",
    "1.2.3",
    "1.2.3.4.5",
    "1..2.3",
    ".1.2.3",
    "1.2.3.",
    " 1.2.3.4",
    "1.2.3.4 ",
    "1.2.3.4\n",
    "\t1.2.3.4",
    "1.2.3.256",
    "1.2.3.-4",
    "+1.2.3.4",
    "1.2.3.4/32",
    "1.2.3.4%en0",
    "1.2.3.1000",
    "1.2.3.0x1",
    "1,2,3,4",
    "٠.٠.٠.٠",
    "1.2.3.٤",
    "１.２.３.４",
    "localhost",
    "",
    " ",
    ".",
    "...",
    "0",
    "1",
    "4294967295",
    "1.2.3.4e0",
]

V6_TEXTS = [
    "::",
    "::1",
    "::2",
    "1::",
    "1::2",
    "::ffff:1.2.3.4",
    "::ffff:127.0.0.1",
    "::ffff:0.0.0.0",
    "::ffff:224.0.0.1",
    "::ffff:7f00:1",
    "::ffff:0:0",
    "::FFFF:1.2.3.4",
    "::fffe:1.2.3.4",
    "64:ff9b::1.2.3.4",
    "fe80::1",
    "fe80::1%en0",
    "fe80::1%",
    "fe80::1%%",
    "fe80::1%a%b",
    "fe80::1%0",
    "fe80::1%en0/64",
    "[::1]",
    "[::1]:80",
    "::1]",
    "1:2:3:4:5:6:7:8",
    "1:2:3:4:5:6:7::",
    "::2:3:4:5:6:7:8",
    "1:2:3:4:5:6:7:8:9",
    "1:2:3:4:5:6:7",
    "1:2:3:4:5:6::8",
    "1::3:4:5:6:7:8",
    "::1.2.3.4",
    "1::1.2.3.4",
    "::1.2.3",
    "::1.2.3.4.5",
    "::ffff:1.2.3",
    "::ffff:01.2.3.4",
    "1:2:3:4:5:6:1.2.3.4",
    "1:2:3:4:5:6:7:1.2.3.4",
    "FFFF::",
    "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
    "0:0:0:0:0:0:0:0",
    "0:0:0:0:0:0:0:1",
    "0000:0000:0000:0000:0000:0000:0000:0001",
    "00000::",
    "12345::",
    "1:::2",
    ":1::2",
    "1::2:",
    ":1:2:3:4:5:6:7",
    "1:2:3:4:5:6:7:",
    "::g",
    "::+1",
    "::0x1",
    "::1_0",
    ":: 1",
    " ::1",
    "::1 ",
    "::1\n",
    "::١",
    "ff00::",
    "ff02::1",
    "feff::",
    "2001:db8::",
    "2001:db8:0:0:1:0:0:1",
    "2001:0db8:0000:0000:0001:0000:0000:0001",
    "2001:db8::1:0:0:1",
    "1:0:0:2:0:0:0:3",
    "1:0:0:0:2:0:0:3",
    "0:1:0:0:2:0:0:3",
    "::1::",
    ":::",
    "::::",
    "1:2",
    "1",
    ":",
]

PREFIXES = [
    "",
    "0",
    "00",
    "000",
    "0000",
    "1",
    "8",
    "08",
    "16",
    "24",
    "31",
    "32",
    "33",
    "48",
    "64",
    "127",
    "128",
    "129",
    "255",
    "-1",
    "+8",
    " 8",
    "8 ",
    "8\n",
    "1e1",
    "0x8",
    "٨",
    "８",
    "8.0",
    "255.255.255.0",
    "255.255.0.0",
    "255.0.0.0",
    "255.255.255.255",
    "255.255.255.254",
    "255.255.255.252",
    "255.255.255.128",
    "128.0.0.0",
    "0.0.0.0",
    "0.0.0.255",
    "0.0.255.255",
    "0.255.255.255",
    "0.0.0.1",
    "0.0.0.3",
    "255.0.255.0",
    "0.255.0.255",
    "255.255.255.256",
    "255.255.255",
    "255.255.255.255.255",
    "ffff:ffff::",
    "::",
    "8/8",
    "9" * 40,
    "0" * 40 + "8",
    "0" * 4400 + "8",
]


def describe_address(text: str) -> dict[str, Any]:
    try:
        address = ip_address(text)
    except ValueError:
        return {"err": True}
    mapped = getattr(address, "ipv4_mapped", None)
    normalized = mapped if mapped is not None else address
    return {
        "ok": str(address),
        "v": address.version,
        "loopback": address.is_loopback,
        "unspecified": address.is_unspecified,
        "multicast": address.is_multicast,
        "mapped": None if mapped is None else str(mapped),
        "unmapped": str(normalized),
    }


def describe_network(text: str) -> dict[str, Any]:
    try:
        network = ip_network(text, strict=False)
    except ValueError:
        return {"err": True}
    return {"ok": str(network), "prefix": network.prefixlen, "v": network.version}


def describe_canonical(text: str) -> dict[str, Any]:
    try:
        return {"ok": _canonical_ip_entry(text)}
    except ValueError:
        return {"err": True}


def random_v4(rng: random.Random) -> str:
    style = rng.random()
    if style < 0.15:
        return rng.choice(["127", "10", "192", "172", "0", "255", "224"]) + "".join(
            f".{rng.choice([0, 1, 16, 31, 127, 128, 254, 255])}" for _ in range(3)
        )
    return str(IPv4Address(rng.getrandbits(32)))


def random_v6(rng: random.Random) -> str:
    kind = rng.random()
    if kind < 0.2:
        # Mapped and compatible forms.
        v4 = random_v4(rng)
        return rng.choice(["::ffff:", "::FFFF:", "::", "64:ff9b::", "::fffe:"]) + v4
    if kind < 0.45:
        # Many zero hextets: compression has to choose.
        hextets = [rng.choice([0, 0, 0, 1, 0xFFFF, 0xDB8]) for _ in range(8)]
    else:
        hextets = [rng.getrandbits(16) for _ in range(8)]
    style = rng.random()
    if style < 0.3:
        return ":".join(f"{h:x}" for h in hextets)
    if style < 0.5:
        return ":".join(f"{h:04X}" for h in hextets)
    if style < 0.8:
        return str(IPv6Address(int("".join(f"{h:04x}" for h in hextets), 16)))
    text = str(IPv6Address(int("".join(f"{h:04x}" for h in hextets), 16)))
    return text + rng.choice(["%en0", "%1", "%eth0.1", "%"])


def mutate(rng: random.Random, text: str) -> str:
    chars = list(text)
    for _ in range(rng.randint(1, 2)):
        kind = rng.random()
        if not chars:
            chars.append(rng.choice("0:./%"))
            continue
        pos = rng.randrange(len(chars))
        if kind < 0.35:
            chars[pos] = rng.choice("0123456789abcdefABCDEF:./% -+gx\u0661")
        elif kind < 0.65:
            del chars[pos]
        else:
            chars.insert(pos, rng.choice("0123456789abcdef:./%"))
    return "".join(chars)


def main() -> None:
    rng = random.Random(20260312)
    address_texts: list[str] = [*V4_TEXTS, *V6_TEXTS]
    for _ in range(700):
        address_texts.append(random_v4(rng))
        address_texts.append(random_v6(rng))
    base = list(address_texts)
    for _ in range(1400):
        address_texts.append(mutate(rng, rng.choice(base)))
    address_texts.extend(tricky_strings(11, 200, 12))

    network_texts: list[str] = []
    for text in [*V4_TEXTS[:20], *V6_TEXTS[:30]]:
        network_texts.append(text)
        for prefix in PREFIXES:
            network_texts.append(f"{text}/{prefix}")
    for _ in range(500):
        addr = random_v4(rng) if rng.random() < 0.5 else random_v6(rng)
        prefix = rng.choice(
            [str(rng.randint(0, 130)), rng.choice(PREFIXES), str(rng.randint(0, 32))]
        )
        network_texts.append(f"{addr}/{prefix}")
    base_networks = list(network_texts)
    for _ in range(900):
        network_texts.append(mutate(rng, rng.choice(base_networks)))
    network_texts.extend(f"{a}/{b}/{c}" for a, b, c in [("1.2.3.4", "8", "8")])
    network_texts.extend(tricky_strings(12, 120, 12))

    contains: list[list[Any]] = []
    valid_networks = [t for t in network_texts if "err" not in describe_network(t)]
    valid_addresses = [t for t in address_texts if "err" not in describe_address(t)]
    rng.shuffle(valid_networks)
    rng.shuffle(valid_addresses)
    for index in range(1500):
        network_text = valid_networks[index % len(valid_networks)]
        network = ip_network(network_text, strict=False)
        if rng.random() < 0.55:
            # An address inside the network, so that "yes" answers are common.
            offset = rng.getrandbits(network.max_prefixlen - network.prefixlen or 1)
            offset %= network.num_addresses
            address = network.network_address + offset
            address_text = str(address)
            if rng.random() < 0.15 and network.version == 4:
                address_text = f"::ffff:{address_text}"
        else:
            address_text = valid_addresses[rng.randrange(len(valid_addresses))]
        address = ip_address(address_text)
        contains.append([network_text, address_text, address in network])

    data = {
        "addresses": [
            {"in": text, "out": describe_address(text)} for text in address_texts
        ],
        "networks": [
            {"in": text, "out": describe_network(text)} for text in network_texts
        ],
        "contains": [
            {"network": n, "address": a, "out": out} for n, a, out in contains
        ],
        "canonical": [
            {"in": text, "out": describe_canonical(text)}
            for text in [*address_texts[:900], *network_texts[:900]]
        ],
    }
    write_vectors("web_net", data)


if __name__ == "__main__":
    main()
