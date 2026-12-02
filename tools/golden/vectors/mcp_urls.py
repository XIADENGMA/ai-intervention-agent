"""Record the URL helpers of `server_config.py`.

The MCP process builds the Web UI address from the configured host and port, and decides
from a URL whether it points at this machine. The loopback check goes through Python's
`urlparse` and `ipaddress`, which have their own rules for brackets, scope ids, control
characters and look-alike characters, so the cases try all of those.
"""

from __future__ import annotations

import random
from typing import Any

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import server_config as sc  # noqa: E402
from ai_intervention_agent import web_ui_auth  # noqa: E402

HOSTS = [
    "localhost",
    "LOCALHOST",
    "LocalHost",
    "localhost.",
    "127.0.0.1",
    "127.1",
    "127.0.0.01",
    "127.0.0.001",
    "127.255.255.254",
    "128.0.0.1",
    "0.0.0.0",
    "0",
    "::1",
    "[::1]",
    "[::]",
    "[0:0:0:0:0:0:0:1]",
    "[0000:0000:0000:0000:0000:0000:0000:0001]",
    "[00000::1]",
    "[::0001]",
    "[::ffff:127.0.0.1]",
    "[::ffff:127.0.0.2]",
    "[::ffff:0.0.0.0]",
    "[::ffff:7f00:1]",
    "[::FFFF:127.0.0.1]",
    "[::fffe:127.0.0.1]",
    "[64:ff9b::127.0.0.1]",
    "[127.0.0.1]",
    "[0.0.0.0]",
    "[v1.x]",
    "[V1.x]",
    "[v1.]",
    "[vx.y]",
    "[v.y]",
    "[vFF.a]",
    "[::1%eth0]",
    "[::1%]",
    "[::1%%]",
    "[::1%a%b]",
    "[fe80::1%25eth0]",
    "[::%en0]",
    "[::1",
    "::1]",
    "[[::1]]",
    "[::1][::1]",
    "x[::1]",
    "[::1]x",
    "[:::1]",
    "[1:2:3:4:5:6:7:8:9]",
    "[1:2:3:4:5:6:7::]",
    "[1::2::3]",
    "[::1.2.3.4]",
    "[::1.2.3]",
    "[1:2:3:4:5:6:1.2.3.4]",
    "[1:2:3:4:5:6:7:1.2.3.4]",
    "[g::1]",
    "[::٣]",
    "[ ::1]",
    "[::1 ]",
    "[]",
    "[",
    "]",
    "ａｂｃ",
    "ｌｏｃａｌｈｏｓｔ",
    "℀",
    "a℀b",
    "ａ＠b",
    "a＃b",
    "ａ／b",
    "ａ？b",
    "a﹕b",
    "localhost%20",
    " localhost",
    "localhost ",
    "local\nhost",
    "local\thost",
    "\x00localhost",
    "127.0.0.１",
    "１２７.0.0.1",
    "example.com",
    "192.168.1.1",
    "10.0.0.1",
    "169.254.1.1",
    "255.255.255.255",
    "1.2.3",
    "1.2.3.4.5",
    "256.0.0.1",
    "1..2.3",
    ".1.2.3",
    "[1::]",
    "",
    "user@localhost",
    "u:p@127.0.0.1",
    "@127.0.0.1",
    "a@b@127.0.0.1",
    "a@[::1]",
    "a[x@[::1]",
    "a]x@[::1]",
    "127.0.0.1@evil.com",
    "evil.com@127.0.0.1",
    "x＠y@127.0.0.1",
    "u：p@localhost",
    "u\u0308@127.0.0.1",
    "127.0.0.1:８０",
    "127.0.0.1:８０﹕",
    "[::1]:８０",
    "a℀@[::1]",
    "ü@127.0.0.1",
    "0x7f.0.0.1",
    "2130706433",
    "0177.0.0.1",
]
PREFIXES = [
    "http://",
    "https://",
    "HTTP://",
    "ftp://",
    "//",
    "  http://",
    "\t http://",
    "\x00http://",
    "\x1fhttp://",
    "\x01\x02http://",
    "http:/",
    "http:",
    "http:///",
    "h t t p://",
    "1http://",
    "-http://",
    "+x://",
    "ä://",
    "http\n://",
    "ht\ttp://",
    "",
    "/",
    "x/",
    "://",
    "file:///",
    "javascript:",
    "\u3000http://",
    "\u200bhttp://",
]
SUFFIXES = [
    "",
    ":80",
    ":8080",
    ":",
    ":abc",
    ":99999",
    "/",
    "/x?y#z",
    "?q",
    "#f",
    "/a@b",
    ":80/path",
    " ",
    "\n",
]


def run(function: Any, *args: Any) -> Any:
    try:
        return function(*args)
    except Exception as error:
        return {"error": str(error), "type": type(error).__name__}


class _Config:
    def __init__(self, token: str) -> None:
        self.token = token

    def get_network_security_config(self) -> dict[str, str]:
        return {"api_token": self.token}


TOKENS = ["", "short", "t" * 20]


def auth_cases() -> list[dict[str, Any]]:
    """The token wall rules for a client: which hosts count as this computer."""
    hosts = [
        *HOSTS,
        *(host.strip("[]") for host in HOSTS),
        "::",
        "[::]",
        " localhost ",
        " [::1] ",
        "::ffff:0.0.0.0",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "192.168.1.5",
        "10.0.0.1",
        "ai.local",
        "\x1clocalhost\x1c",
        "\u212aocalhost",
        "[[::1]]",
        "[::1",
        "::1]",
        "",
        " ",
        "[]",
    ]
    cases = []
    for host in hosts:
        entry: dict[str, Any] = {
            "host": host,
            "loopback": web_ui_auth.is_loopback_address(host),
            "wildcard": web_ui_auth.bind_host_is_wildcard(host),
        }
        for token in TOKENS:
            header = web_ui_auth.token_header_for(host, lambda t=token: _Config(t))
            entry[f"token_{len(token)}"] = header.get(web_ui_auth.TOKEN_HEADER)
        cases.append(entry)
    return cases


def main() -> None:
    rng = random.Random(41)
    urls: list[Any] = []
    for host in HOSTS:
        for prefix in ("http://", "//", "", "https://user@"):
            urls.append(prefix + host)
    for host in HOSTS[:60]:
        for suffix in SUFFIXES:
            urls.append("http://" + host + suffix)
    for prefix in PREFIXES:
        for host in ("localhost", "127.0.0.1", "[::1]", "example.com"):
            urls.append(prefix + host)
            urls.append(prefix + host + ":8080/x")
    for _ in range(900):
        urls.append(rng.choice(PREFIXES) + rng.choice(HOSTS) + rng.choice(SUFFIXES))
    urls += tricky_strings(51, 120, max_len=10)
    urls += ["http://" + text + "/x" for text in tricky_strings(53, 120, max_len=8)]
    urls += [
        "",
        " ",
        "\n",
        "http://",
        "http:// ",
        "localhost:8080",
        "127.0.0.1:8080",
        "[::1]:8080",
        "::1",
        None,
        5,
        [],
        {},
        True,
    ]
    loopback = [{"in": url, "out": run(sc.is_loopback_url, url)} for url in urls]

    hosts = [
        *HOSTS,
        "::",
        "0.0.0.0",
        "[::1]",
        "[::]",
        "::1",
        "fe80::1",
        "2001:db8::1",
        "[2001:db8::1]",
        "[",
        "a:b",
        ":",
    ]
    base: list[dict[str, Any]] = []
    for host in hosts:
        base.append(
            {
                "host": host,
                "target": sc.get_target_host(host),
                "url_host": sc.format_url_host(host),
                "base": sc.get_target_base_url(host, 8080),
            }
        )
    for port in (1, 80, 8080, 65535, 0, -1, 99999):
        base.append(
            {
                "host": "127.0.0.1",
                "port": port,
                "base": sc.get_target_base_url("127.0.0.1", port),
            }
        )
    write_vectors(
        "mcp_urls", {"loopback": loopback, "base": base, "auth": auth_cases()}
    )


if __name__ == "__main__":
    main()
