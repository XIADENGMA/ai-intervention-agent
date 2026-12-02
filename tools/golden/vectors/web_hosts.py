"""Record vectors for `web::hosts` and `web::urlsplit`: which `Host` values the Web UI answers to.

Sets:

- `isdigit`: the ranges of `str.isdigit()`, to compare for every code point.
- `urlsplit`: scheme, netloc, hostname, port, path and query of `urlsplit(text)`, or the
  `ValueError`.
- `candidates`: `_normalize_trusted_host_candidate`.
- `mdns`: `normalize_mdns_hostname`.
- `build`: the names and the card switch of `build_trusted_hosts`.
- `trusted`: Werkzeug's `host_is_trusted` (with the IPv6 wrapper) on a built list. The idna
  codec refuses some entries (an empty label, a label of 64 characters). Werkzeug then answers
  `False` for the whole scan.
- `get_host`: Werkzeug's `get_host` for `http` with a header and a server address.
- `cards`: `this_computer_hosts` and `is_network_card_address` for a fake card list.

The network cards are faked by replacing `psutil.net_if_addrs`.
"""

from __future__ import annotations

import random
import socket
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast
from urllib.parse import urlsplit

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, ranges, tricky_strings, write_vectors

isolate_config()

import psutil  # noqa: E402
from werkzeug.exceptions import SecurityError  # noqa: E402
from werkzeug.sansio import utils as werkzeug_utils  # noqa: E402

from ai_intervention_agent import web_ui_security  # noqa: E402
from ai_intervention_agent.web_ui_mdns_utils import normalize_mdns_hostname  # noqa: E402
from ai_intervention_agent.web_ui_security import (  # noqa: E402
    _normalize_trusted_host_candidate,
    build_trusted_hosts,
    ensure_ipv6_trusted_hosts_support,
    is_network_card_address,
    this_computer_hosts,
)

web_ui_security.logger = cast(
    "Any",
    SimpleNamespace(
        **{
            name: (lambda *args, **kwargs: None)
            for name in (
                "debug",
                "info",
                "warning",
                "warning_once",
                "error",
                "exception",
            )
        }
    ),
)

FAKE_CARDS: list[str] = []


def use_cards(cards: list[str]) -> None:
    FAKE_CARDS.clear()
    FAKE_CARDS.extend(cards)


def fake_net_if_addrs() -> dict[str, list[Any]]:
    entries = []
    for address in FAKE_CARDS:
        family = socket.AF_INET6 if ":" in address else socket.AF_INET
        entries.append(SimpleNamespace(family=family, address=address))
    # A hardware address is in the list on macOS and Linux. It must be skipped.
    entries.append(SimpleNamespace(family=psutil.AF_LINK, address="aa:bb:cc:dd:ee:ff"))
    return {"en0": entries}


psutil.net_if_addrs = cast("Any", fake_net_if_addrs)
ensure_ipv6_trusted_hosts_support()

CARD_SETS = [
    ["192.168.1.5", "fe80::1%en0", "10.0.0.7", "127.0.0.1", "::1", "169.254.9.9"],
    ["224.0.0.251", "fd00::5", "::", "0.0.0.0", "::ffff:192.168.9.9", "2001:db8::abcd"],
    [],
    ["192.168.1.5", "192.168.1.5", "fe80::1%en1", "fe80::1%en0"],
]

HOST_HEADERS = [
    "localhost",
    "localhost:8081",
    "localhost:80",
    "localhost:443",
    "LOCALHOST",
    "Localhost:8081",
    "127.0.0.1",
    "127.0.0.1:8081",
    "127.0.0.1:80",
    "[::1]",
    "[::1]:8081",
    "[::1]:80",
    "[0:0:0:0:0:0:0:1]",
    "[0000::0001]:9",
    "[::2]",
    "[::ffff:127.0.0.1]",
    "[::ffff:7f00:1]",
    "[1.2.3.4]",
    "[FE80::1]",
    "[fe80::1]:8081",
    "ai.local",
    "ai.local:80",
    "box.local",
    "example.com",
    "dev.example.com",
    "x.dev.example.com",
    "evil.example.org",
    "192.168.1.5",
    "192.168.1.5:8081",
    "10.0.0.7",
    "10.0.0.9",
    "[fd00::5]",
    "[2001:db8::abcd]",
    "[2001:DB8::ABCD]:8081",
    "xn--r8jz45g.jp",
    "xn--bcher-kva.de",
    "strasse.de",
    "xn--strae-oqa.de",
    "例え.jp",
    "",
    " ",
    " localhost",
    "localhost ",
    "localhost\n",
    "localhost\t",
    "localhost:",
    "localhost:0",
    "localhost:00080",
    "localhost:65535",
    "localhost:65536",
    "localhost:99999",
    "localhost:123456",
    "localhost:+80",
    "localhost:８０",
    "local_host",
    "a..b",
    "a.b.",
    "-",
    ".",
    "..",
    "[::1",
    "::1]",
    "[::]",
    "[:]",
    "[1:]",
    "[:1]",
    "[g::1]",
    "[::1]x",
    "[::1]:",
    "user@localhost",
    "localhost/",
    "localhost#",
    "a" * 64 + ".com",
    "a" * 63 + ".com",
    ":80",
    "localhost:80:80",
    "0.0.0.0",
    "[::1]:99999",
    "ａ.com",
]

BIND_HOSTS = [
    "127.0.0.1",
    "localhost",
    "::1",
    "0.0.0.0",
    "::",
    "[::]",
    "192.168.1.5",
    "10.0.0.7",
    "example.com",
    "",
    " 0.0.0.0 ",
]

MDNS_NAMES = ["ai.local", "", " ", "box", "box.lan.", " Box.Local ", ".", "a.b.c", "AI"]

EXTERNAL_URLS = [
    "",
    "https://ai.example.com",
    "https://ai.example.com:8443/",
    "http://[::1]:8081",
    "http://[fe80::1%25en0]/",
    "ftp://x.example.com",
    "example.org",
    "example.org:8080",
    "https://",
    "not a url",
    "://x",
    "https://x y",
    "https://[::1",
    "HTTPS://UPPER.Example.COM/path?x=1#y",
    "https://user:pw@auth.example.com:99999",
    "//proto-relative.example.com",
]

CONFIGURED = [
    "dev.example.com",
    ".example.com",
    "*.example.com",
    "[::1]",
    "[2001:db8::abcd]",
    "2001:DB8:0:0:0:0:0:ABCD",
    "10.0.0.5",
    "10.0.0.5:8081",
    "https://a.example.com",
    "http://b.example.com:8080/x",
    " spaced.example.com ",
    "UPPER.example.com",
    "dup.example.com",
    "dup.example.com",
    "ex ample",
    "例え.jp",
    "bücher.de",
    "straße.de",
    "Σίσυφος.gr",
    "a..b",
    "a" * 70 + ".com",
    "0.0.0.0",
    "::",
    "::0",
    "0:0:0:0:0:0:0:0",
    "trailing.dot.",
    "trailing.dots...",
    "a:b:c",
    "host:②",
    "host:x",
    "[fe80::1%en0]",
    "fe80::1%en0",
    "",
    "   ",
    "xn--r8jz45g.jp",
    "UnicodeHost.例",
    "::ffff:10.0.0.5",
    "[::ffff:10.0.0.5]",
    "ws://ws.example.com",
]

URL_SCHEMES = [
    "",
    "http",
    "HTTPS",
    "vscode-webview",
    "ws",
    "1http",
    "ht tp",
    "a+b-c.d",
    "-x",
]
URL_SEPS = ["://", ":", "//", ":/", "", "\t://", ":\n//"]
URL_USERS = ["", "user@", "user:pw@", "@", "a@b@"]
URL_HOSTS = [
    "example.com",
    "EXAMPLE.com",
    "[::1]",
    "[::1",
    "::1]",
    "[1.2.3.4]",
    "[v1.x]",
    "[vz.x]",
    "[V1F.abc]",
    "[v1.]",
    "[fe80::1%25eth0]",
    "[fe80::1%eth0]",
    "[FE80::1%ETH0]",
    "x[::1]",
    "[::1]x",
    "ａ.com",
    "a\u2100b",
    "a\uff20b.com",
    "a\uff1ab.com",
    "\u2105",
    "xn--r8jz45g.jp",
    "例え.jp",
    "",
    "[]",
    "[ ]",
    "[::1][::2]",
    "a b",
    "a\tb",
    "[::1\n]",
    "localhost",
    "127.0.0.1",
    "[::ffff:1.2.3.4]",
    "[::1%2525]",
    "ex%41mple.com",
]
URL_PORTS = [
    "",
    ":80",
    ":0",
    ":65535",
    ":65536",
    ":x",
    ":",
    ":８０",
    ":99999999999",
    ":+1",
    ":-1",
    ":1_0",
]
URL_TAILS = [
    "",
    "/",
    "/x",
    "?q",
    "#f",
    "/x?q#f",
    "\\x",
    "/a%20b?x=1&y=2#z",
    "//x",
    "?",
    "#",
    "/?#",
    "/a?b?c#d#e",
    "/\u00e9?\u4e2d",
]


def describe_urlsplit(text: str) -> dict[str, Any]:
    try:
        parts = urlsplit(text)
    except ValueError:
        return {"err": True}
    try:
        port: Any = parts.port
    except ValueError:
        port = "err"
    return {
        "scheme": parts.scheme,
        "netloc": parts.netloc,
        "hostname": parts.hostname,
        "port": port,
        "path": parts.path,
        "query": parts.query,
    }


def record_urlsplit(rng: random.Random) -> list[dict[str, Any]]:
    texts = []
    for scheme in URL_SCHEMES:
        for sep in URL_SEPS:
            texts.append(f"{scheme}{sep}example.com:8080/x")
    for _ in range(3500):
        texts.append(
            rng.choice(URL_SCHEMES)
            + rng.choice(URL_SEPS)
            + rng.choice(URL_USERS)
            + rng.choice(URL_HOSTS)
            + rng.choice(URL_PORTS)
            + rng.choice(URL_TAILS)
        )
    for text in [*texts[:200]]:
        texts.append("  " + text)
        texts.append("\x01\x1f " + text)
    texts.extend(
        [
            "",
            " ",
            "null",
            "example.com",
            "example.com:80",
            "localhost:8081",
            "//",
            "///",
            "http://",
            "http:///x",
        ]
    )
    texts.extend(tricky_strings(51, 150, 16))
    return [{"in": text, "out": describe_urlsplit(text)} for text in texts]


def record_candidates(rng: random.Random) -> list[dict[str, Any]]:
    texts = [*CONFIGURED, *EXTERNAL_URLS, *HOST_HEADERS, *BIND_HOSTS]
    texts.extend(tricky_strings(61, 150, 14))
    for _ in range(500):
        texts.append(
            rng.choice(["", "http://", "https://", " ", "["])
            + rng.choice(URL_HOSTS + CONFIGURED)
            + rng.choice(URL_PORTS)
        )
    return [
        {"in": text, "out": _normalize_trusted_host_candidate(text)} for text in texts
    ]


def record_mdns() -> list[dict[str, Any]]:
    texts = [*MDNS_NAMES, "ai.", "a.", "..", " . ", "x" * 5, "名字"]
    return [{"in": text, "out": normalize_mdns_hostname(text)} for text in texts]


def build(case: dict[str, Any]):
    return build_trusted_hosts(
        host=case["host"],
        mdns_hostname=case["mdns"],
        external_base_url=case["external"],
        configured_trusted_hosts=case["configured"],
    )


def build_cases(rng: random.Random, count: int) -> list[dict[str, Any]]:
    cases = []
    for _ in range(count):
        cases.append(
            {
                "host": rng.choice(BIND_HOSTS),
                "mdns": rng.choice(MDNS_NAMES),
                "external": rng.choice(EXTERNAL_URLS),
                "configured": [
                    rng.choice(CONFIGURED) for _ in range(rng.choice([0, 0, 1, 2, 4]))
                ],
            }
        )
    # Every entry alone, so that no list hides another one's refusal.
    for entry in CONFIGURED:
        cases.append(
            {
                "host": "127.0.0.1",
                "mdns": "ai.local",
                "external": "",
                "configured": [entry],
            }
        )
    for url in EXTERNAL_URLS:
        cases.append(
            {"host": "127.0.0.1", "mdns": "ai.local", "external": url, "configured": []}
        )
    return cases


def record_build(rng: random.Random) -> list[dict[str, Any]]:
    out = []
    for case in build_cases(rng, 400):
        hosts = build(case)
        out.append(
            {
                **case,
                "out": {
                    "names": list(hosts.names),
                    "this_computer": hosts.this_computer,
                },
            }
        )
    return out


def check_trusted(hosts: Any, header: str) -> bool:
    return bool(werkzeug_utils.host_is_trusted(header, hosts))


def record_trusted(rng: random.Random) -> list[dict[str, Any]]:
    out = []
    for case in build_cases(rng, 260):
        cards = rng.choice(CARD_SETS)
        use_cards(cards)
        hosts = build(case)
        headers = rng.sample(HOST_HEADERS, 14)
        # Every name the list holds, as a header, with and without a port.
        for name in hosts.names[:6]:
            headers.append(name)
            headers.append(f"{name}:8081")
        for card in this_computer_hosts()[:2]:
            headers.append(card)
        for header in headers:
            out.append(
                {
                    **case,
                    "cards": cards,
                    "header": header,
                    "out": check_trusted(hosts, header),
                }
            )
    return out


def record_get_host(rng: random.Random) -> list[dict[str, Any]]:
    out = []
    servers = [
        ("127.0.0.1", 8081),
        ("::1", 8081),
        ("0.0.0.0", 8081),
        ("::", 80),
        ("192.168.1.5", 80),
        ("localhost", 8081),
        ("[::1]", 8081),
    ]
    headers: list[str | None] = [None, *HOST_HEADERS]
    for case in build_cases(rng, 120):
        cards = rng.choice(CARD_SETS)
        use_cards(cards)
        hosts = build(case)
        for header in rng.sample(headers, 10):
            server = rng.choice(servers)
            try:
                result: Any = werkzeug_utils.get_host("http", header, server, hosts)
            except SecurityError:
                result = {"err": "untrusted"}
            out.append(
                {
                    **case,
                    "cards": cards,
                    "header": header,
                    "server": list(server),
                    "out": result,
                }
            )
    return out


def record_cards() -> list[dict[str, Any]]:
    out = []
    values = [
        "192.168.1.5",
        "192.168.1.5%en0",
        " 192.168.1.5 ",
        "::ffff:192.168.1.5",
        "::ffff:c0a8:105",
        "fe80::1",
        "fe80::1%en0",
        "FE80::1",
        "10.0.0.7",
        "10.9.9.9",
        "127.0.0.1",
        "::1",
        "::",
        "0.0.0.0",
        "224.0.0.251",
        "169.254.9.9",
        "fd00::5",
        "2001:db8::abcd",
        "2001:DB8::ABCD",
        "junk",
        "",
        "1.2.3",
        "localhost",
    ]
    for cards in CARD_SETS:
        use_cards(cards)
        out.append(
            {
                "cards": cards,
                "hosts": this_computer_hosts(),
                "checks": [
                    {"value": value, "out": is_network_card_address(value)}
                    for value in values
                ],
            }
        )
    return out


def main() -> None:
    rng = random.Random(20260602)
    data = {
        "isdigit": ranges([cp for cp in range(0x110000) if chr(cp).isdigit()]),
        "urlsplit": record_urlsplit(rng),
        "candidates": record_candidates(rng),
        "mdns": record_mdns(),
        "build": record_build(rng),
        "trusted": record_trusted(rng),
        "get_host": record_get_host(rng),
        "cards": record_cards(),
    }
    write_vectors("web_hosts", data)


if __name__ == "__main__":
    main()
