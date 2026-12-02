"""Generators for the network recorders: addresses, networks and lists that mix good and bad entries.

A generator builds valid text first, then applies up to two edits (drop, double, replace or insert
a character), so that the cases sit near the edge of what Python's `ipaddress` accepts.
"""

from __future__ import annotations

import random
from typing import Any

from _util import padded

V4_OCTETS = [
    "0",
    "1",
    "7",
    "9",
    "10",
    "99",
    "100",
    "127",
    "128",
    "172",
    "191",
    "192",
    "199",
    "200",
    "249",
    "250",
    "254",
    "255",
    "256",
    "300",
    "999",
    "1000",
    "00",
    "01",
    "001",
    "010",
    "0x1",
    "1e1",
    "+1",
    "-1",
    " 1",
    "1 ",
    "٣",
    "٢٥٥",
    "１",
    "",
    "1_0",
]
HEXTETS = [
    "0",
    "1",
    "a",
    "A",
    "f",
    "ff",
    "fff",
    "ffff",
    "FFFF",
    "dEaD",
    "10000",
    "00000",
    "g",
    "-1",
    "+1",
    " 1",
    "",
    "٣",
    "fe80",
    "2001",
    "db8",
    "0000",
    "0001",
]
PREFIXES = [
    "0",
    "1",
    "7",
    "8",
    "16",
    "24",
    "31",
    "32",
    "33",
    "64",
    "96",
    "127",
    "128",
    "129",
    "255",
    "256",
    "-1",
    "+8",
    "08",
    "032",
    "0032",
    "000",
    "",
    "x",
    " 8",
    "8 ",
    "٨",
    "８",
    "1e1",
    "8.0",
    "255.0.0.0",
    "255.255.255.255",
    "255.255.254.0",
    "0.0.0.0",
    "0.0.0.255",
    "0.255.255.255",
    "255.0.255.0",
    "1.1.1.1",
    "::",
    "ffff::",
]
SCOPES = ["%eth0", "%1", "%", "%%", "%a%b", "%é", "%e th", "%0", "%lo"]
SPECIALS = [
    "localhost",
    "LOCALHOST",
    "Localhost",
    "0.0.0.0",
    "127.0.0.1",
    "::",
    "::1",
    "::0",
    "0::0",
    "0:0:0:0:0:0:0:1",
    "::ffff:127.0.0.1",
    "::FFFF:7f00:1",
    "::ffff:0:0",
    "::ffff:",
    "::ffff:1.2.3",
    "::ffff:1.2.3.4.5",
    "::ffff:0.0.0.0",
    "::ffff:1.2.3.4",
    "::ffff:102:304",
    "64:ff9b::1.2.3.4",
    "1.2.3.4/",
    "/8",
    "/",
    "1.2.3.4//8",
    "1.2.3.4/8/8",
    "  ",
    "",
    "::1%lo",
    "fe80::1%eth0",
    "FE80::1%ETH0",
    "[::1]",
    "::1/128",
    "::1/129",
    "10.0.0.5/8",
    "10.0.0.0/8",
    "192.168.1.1/24",
    "192.168.0.0/16",
    "172.16.0.0/12",
    "255.255.255.255/32",
    "1.2.3.4",
    "01.2.3.4",
    "1.2.3.04",
    "1.2.3.4 ",
    " 1.2.3.4",
    "1.2.3.4\n",
    "1.2.3.4\x00",
    "1..2.3",
    "1.2.3.",
    ".1.2.3",
    "8.8.8.8",
    "2001:db8::/32",
    "2001:db8::1/128",
    "2001:db8::1/64",
    "fe80::/10",
    "fc00::/7",
    "::/0",
    "0.0.0.0/0",
    "::ffff:10.0.0.0/104",
    "::ffff:10.0.0.0/8",
    "1:2:3:4:5:6:7:8",
    "1:2:3:4:5:6:7:8:9",
    "1:2:3:4:5:6:7::",
    "::2:3:4:5:6:7:8",
    "1::8",
    "1:::8",
    "1::2::3",
    ":1:2:3:4:5:6:7",
    "1:2:3:4:5:6:7:",
    "::1.2.3.4",
    "1::1.2.3.4",
    "1:2:3:4:5:6:1.2.3.4",
    "1:2:3:4:5:6:7:1.2.3.4",
    "1.2.3.4::",
    "::1.2.3.4:1",
]


def mutate(rng: random.Random, text: str) -> str:
    """One random edit: drop, double, replace or insert a character."""
    if not text:
        return rng.choice(list("0123456789abcdef:./%"))
    pool = [*"0123456789abcdefABCDEF:./%-+ xXg", "٣", "é", "\x00", "\n"]
    at = rng.randrange(len(text))
    kind = rng.randrange(4)
    if kind == 0:
        return text[:at] + text[at + 1 :]
    if kind == 1:
        return text[:at] + text[at] + text[at:]
    if kind == 2:
        return text[:at] + rng.choice(pool) + text[at + 1 :]
    return text[:at] + rng.choice(pool) + text[at:]


def v4_text(rng: random.Random) -> str:
    count = rng.choice([4, 4, 4, 4, 4, 3, 5, 2, 1])
    parts = []
    for _ in range(count):
        if rng.random() < 0.3:
            parts.append(rng.choice(V4_OCTETS))
        else:
            parts.append(str(rng.randint(0, 255)))
    return ".".join(parts)


def v6_text(rng: random.Random) -> str:
    count = rng.choice([8, 8, 8, 7, 9, 3, 2])
    parts = [
        rng.choice(HEXTETS)
        if rng.random() < 0.3
        else format(rng.randint(0, 0xFFFF), "x")
        for _ in range(count)
    ]
    for _ in range(rng.choice([0, 0, 1, 1, 2])):
        if parts:
            at = rng.randrange(len(parts))
            parts[at : at + rng.randint(1, 4)] = [""]
    text = ":".join(parts)
    if rng.random() < 0.15:
        text = text.rsplit(":", 1)[0] + ":" + v4_text(rng)
    if rng.random() < 0.2:
        text = rng.choice(["::ffff:", "::FFFF:", "0:0:0:0:0:ffff:"]) + (
            v4_text(rng) if rng.random() < 0.5 else "7f00:1"
        )
    if rng.random() < 0.1:
        text += rng.choice(SCOPES)
    return text


def ip_text(rng: random.Random) -> str:
    roll = rng.random()
    if roll < 0.15:
        text = rng.choice(SPECIALS)
    elif roll < 0.5:
        text = v4_text(rng)
    else:
        text = v6_text(rng)
    if rng.random() < 0.3:
        prefix = (
            rng.choice(PREFIXES) if rng.random() < 0.5 else str(rng.randint(0, 130))
        )
        text += "/" + prefix
    for _ in range(rng.choice([0, 0, 0, 1, 1, 2])):
        text = mutate(rng, text)
    if rng.random() < 0.1:
        text = padded(rng, text)
    return text


def ip_texts(seed: int, count: int) -> list[str]:
    rng = random.Random(seed)
    seen: dict[str, None] = dict.fromkeys(SPECIALS)
    while len(seen) < count + len(SPECIALS):
        seen[ip_text(rng)] = None
    return list(seen)


JSON_VALUES: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    2,
    8,
    9,
    100,
    2**40,
    0.0,
    -0.0,
    1.5,
    1e300,
    "",
    " ",
    "0",
    "1",
    "true",
    "none",
    "None",
    "[]",
    [],
    [None],
    [0],
    ["a"],
    ["127.0.0.1"],
    ["127.0.0.1", 5],
    [["127.0.0.1"]],
    {},
    {"a": 1},
]


def lists_of_ips(seed: int, count: int, texts: list[str]) -> list[Any]:
    rng = random.Random(seed)
    out: list[Any] = [[], [""], [" "], ["", "127.0.0.1", ""], [None, "1.1.1.1"]]
    odd = [None, 1, True, 2.5, [], {}, ["a"], {"a": "b"}, "", "   ", "\t"]
    for _ in range(count):
        size = rng.choice([1, 1, 2, 3, 4, 6, 7, 9])
        items: list[Any] = []
        for _ in range(size):
            roll = rng.random()
            if roll < 0.55:
                items.append(rng.choice(texts[:60]))
            elif roll < 0.8:
                items.append(ip_text(rng))
            elif roll < 0.9:
                items.append(padded(rng, v4_text(rng)))
            else:
                items.append(rng.choice(odd))
        if rng.random() < 0.15 and items:
            items.append(items[0])
        out.append(items)
    return out
