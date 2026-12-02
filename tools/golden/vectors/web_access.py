"""Record vectors for `web::access`: the access list, the proxy rules and the bind-host rules.

Sets:

- `forwarded_for`: `_parse_forwarded_for(header, hops)`.
- `client_ip`: `_get_request_client_ip` for a connection address, a header and a hops setting.
- `lists`: what `validate_network_security_config` makes of the two access lists.
- `allowed`: `_is_ip_allowed` for lists, the on/off switch and a client address.
- `https`: `_proxy_says_https` inside a request context.
- `hides`: `_proxy_hides_the_visitor` inside a request context.
- `bind_hosts`: `bind_host_is_loopback`, `bind_host_is_wildcard` and `is_loopback_address`.
- `forwarding_names`: `carries_forwarding_headers`.
"""

from __future__ import annotations

import random
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

import flask  # noqa: E402

from ai_intervention_agent import web_ui_security  # noqa: E402
from ai_intervention_agent.web_ui_auth import (  # noqa: E402
    bind_host_is_loopback,
    bind_host_is_wildcard,
    carries_forwarding_headers,
    is_loopback_address,
)
from ai_intervention_agent.web_ui_security import SecurityMixin  # noqa: E402
from ai_intervention_agent.web_ui_validators import (  # noqa: E402
    validate_network_security_config,
)

# The rules log warnings. The recorder does not need them.
_QUIET = SimpleNamespace(
    **{
        name: (lambda *args, **kwargs: None)
        for name in (
            "debug",
            "info",
            "warning",
            "warning_once",
            "error",
            "exception",
            "critical",
        )
    }
)
web_ui_security.logger = cast("Any", _QUIET)


class Stub(SecurityMixin):
    """A `SecurityMixin` with only the config the rules read."""

    def __init__(self, config: dict[str, Any]) -> None:
        self.network_security_config = config


APP = flask.Flask("web_access_recorder")

HOPS = [-1, 0, 1, 2, 3, 4, 8, 9, 100]

FORWARDED_FOR_HEADERS = [
    "",
    " ",
    "1.2.3.4",
    " 1.2.3.4 ",
    "1.2.3.4, 5.6.7.8",
    "1.2.3.4,5.6.7.8",
    "1.1.1.1, 2.2.2.2, 3.3.3.3",
    "1.1.1.1, 2.2.2.2, 3.3.3.3, 4.4.4.4, 5.5.5.5",
    ",",
    ",,",
    ",,,",
    " , 1.1.1.1",
    "1.1.1.1, ",
    "1.1.1.1,  ,",
    "a,b,c,d,e,f,g,h,i,j,k",
    "::1",
    "::ffff:1.2.3.4",
    "2001:db8::1, 10.0.0.1",
    "unknown",
    "1.1.1.1\t,\u00a0 2.2.2.2\u2003",
    "1.1.1.1,\x85 2.2.2.2",
    "1.2.3.4:5678",
    "[::1]:80",
    "1.1.1.1;for=2.2.2.2",
    "é, ü",
    "1.1.1.1," * 40 + "9.9.9.9",
]

REMOTES = [
    "127.0.0.1",
    "127.1.2.3",
    "::1",
    "::ffff:127.0.0.1",
    "::ffff:7f00:1",
    "::1%lo",
    "10.0.0.5",
    "192.168.1.1",
    "172.16.0.9",
    "203.0.113.9",
    "",
    " ",
    "  127.0.0.1  ",
    "127.0.0.1\n",
    "localhost",
    "junk",
    "0.0.0.0",
    "::",
    "::ffff:10.0.0.1",
    "[::1]",
    "2001:db8::1",
]

ALLOWED_POOL = [
    "127.0.0.0/8",
    "::1/128",
    "192.168.0.0/16",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "10.1.2.3",
    "::ffff:10.1.2.3",
    "fe80::/10",
    "2001:db8::/32",
    "0.0.0.0/0",
    "::/0",
    "junk",
    "",
    "   ",
    " 10.0.0.0/8 ",
    "10.0.0.5/24",
    "1.2.3.4/255.255.255.0",
    "1.2.3.4/0.0.0.255",
    "300.1.1.1",
    "10.0.0.0/33",
    "::1/129",
    "::ffff:0:0/96",
    "::ffff:10.0.0.0/104",
    "203.0.113.0/24",
    "203.0.113.9",
    "2001:db8::1",
    "fe80::1%eth0",
    "fe80::/64",
    "127.0.0.1/8",
    "127.0.0.1/32",
    "localhost",
    "10.0.0.0/8",
    "10.0.0.0/8",
]

CLIENT_POOL = [
    "127.0.0.1",
    "127.9.9.9",
    "::1",
    "::ffff:127.0.0.1",
    "10.1.2.3",
    "10.0.0.5",
    "10.9.9.9",
    "::ffff:10.1.2.3",
    "192.168.0.7",
    "192.168.255.255",
    "172.16.5.5",
    "172.32.0.1",
    "203.0.113.9",
    "203.0.113.200",
    "8.8.8.8",
    "2001:db8::1",
    "2001:db8:ffff::2",
    "fe80::1",
    "fe80::1%eth0",
    "fe80::abcd",
    "1.2.3.4",
    "1.2.3.99",
    "::",
    "0.0.0.0",
    "",
    " ",
    "junk",
    "1.2.3.4:80",
    "10.0.0.5 ",
    "unknown",
]

BIND_HOSTS = [
    "127.0.0.1",
    "127.1.2.3",
    "localhost",
    "LOCALHOST",
    " localhost ",
    "localhost.",
    "[::1]",
    "::1",
    "[::]",
    "::",
    "0.0.0.0",
    "",
    " ",
    "[]",
    "192.168.1.5",
    "10.0.0.1",
    "[2001:db8::1]",
    "[[::1]]",
    "]::1[",
    "::ffff:127.0.0.1",
    "[::ffff:127.0.0.1]",
    "127.0.0.1\n",
    "example.com",
    "0",
    "127.1",
    "2130706433",
    "::1%lo",
    "[::1%lo]",
    "0.0.0.0\t",
    "::ffff:0.0.0.0",
    "\u00a0127.0.0.1\u00a0",
    "[127.0.0.1]",
]

NAME_POOL = [
    "Host",
    "Accept",
    "Forwarded",
    "FORWARDED",
    "X-Real-Ip",
    "x-real-ip",
    "X-Real-IP",
    "X-Forwarded-For",
    "X-Forwarded-Proto",
    "X-Forwarded-Host",
    "X-Forwarded-",
    "X-Forwarded",
    "X-Forward",
    "Via",
    "Content-Type",
    " X-Forwarded-For ",
    "Forwarded ",
    "\u00a0Forwarded",
    "Real-Ip",
    "X-Original-Forwarded-For",
    "",
]


def pick(rng: random.Random, pool: list[str], low: int, high: int) -> list[str]:
    return [rng.choice(pool) for _ in range(rng.randint(low, high))]


def record_forwarded_for(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    headers = [*FORWARDED_FOR_HEADERS, *tricky_strings(31, 60, 20)]
    for header in headers:
        for hops in HOPS:
            cases.append(
                {
                    "header": header,
                    "hops": hops,
                    "out": SecurityMixin._parse_forwarded_for(header, hops),
                }
            )
    for _ in range(400):
        parts = [
            rng.choice(["1.2.3.4", " 5.6.7.8 ", "", "x", "::1", "\t"])
            for _ in range(rng.randint(0, 12))
        ]
        header = ",".join(parts)
        hops = rng.choice(HOPS)
        cases.append(
            {
                "header": header,
                "hops": hops,
                "out": SecurityMixin._parse_forwarded_for(header, hops),
            }
        )
    return cases


def record_client_ip(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    xffs = [*FORWARDED_FOR_HEADERS[:22], "9.9.9.9, 127.0.0.1", "unknown"]
    for remote in REMOTES:
        for xff in xffs:
            hops = rng.choice(HOPS)
            stub = Stub({"trusted_proxy_hops": hops})
            environ = {"REMOTE_ADDR": remote, "HTTP_X_FORWARDED_FOR": xff}
            cases.append(
                {
                    "remote": remote,
                    "xff": xff,
                    "hops": hops,
                    "out": stub._get_request_client_ip(environ),
                }
            )
    for remote in ("127.0.0.1", "::1"):
        for xff in xffs[:10]:
            for hops in HOPS:
                stub = Stub({"trusted_proxy_hops": hops})
                environ = {"REMOTE_ADDR": remote, "HTTP_X_FORWARDED_FOR": xff}
                cases.append(
                    {
                        "remote": remote,
                        "xff": xff,
                        "hops": hops,
                        "out": stub._get_request_client_ip(environ),
                    }
                )
    # No header at all is a different input from an empty header only in the environ.
    stub = Stub({"trusted_proxy_hops": 1})
    cases.append(
        {
            "remote": "127.0.0.1",
            "xff": "",
            "hops": 1,
            "out": stub._get_request_client_ip({"REMOTE_ADDR": "127.0.0.1"}),
        }
    )
    return cases


def record_lists_and_allowed(
    rng: random.Random,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    lists = []
    allowed = []
    for _ in range(700):
        allow = pick(rng, ALLOWED_POOL, 0, 5)
        block = pick(rng, ALLOWED_POOL, 0, 4)
        enabled = rng.random() > 0.1
        config = validate_network_security_config(
            {
                "allowed_networks": allow,
                "blocked_ips": block,
                "access_control_enabled": enabled,
            }
        )
        lists.append(
            {
                "allowed": allow,
                "blocked": block,
                "out": {
                    "allowed": config["allowed_networks"],
                    "blocked": config["blocked_ips"],
                },
            }
        )
        stub = Stub(config)
        for _ in range(6):
            client = rng.choice(CLIENT_POOL)
            allowed.append(
                {
                    "allowed": allow,
                    "blocked": block,
                    "enabled": enabled,
                    "client": client,
                    "out": stub._is_ip_allowed(client),
                }
            )
    # The default lists, which a fresh install runs with.
    config = validate_network_security_config({})
    stub = Stub(config)
    default_allowed = config["allowed_networks"]
    for client in CLIENT_POOL:
        allowed.append(
            {
                "allowed": default_allowed,
                "blocked": [],
                "enabled": True,
                "client": client,
                "out": stub._is_ip_allowed(client),
            }
        )
    return lists, allowed


def record_https(rng: random.Random) -> list[dict[str, Any]]:
    protos = [
        "",
        "https",
        "HTTPS",
        " https ",
        "http",
        "http, https",
        "https, http",
        "https,https",
        "http,http,https",
        "https, http, http",
        ",",
        "https;",
        "h t t p s",
        "\u00a0https\u00a0",
        "ſ",
    ]
    cases = []
    for remote in ("127.0.0.1", "::1", "::ffff:127.0.0.1", "10.0.0.5", "junk"):
        for proto in protos:
            hops = rng.choice(HOPS)
            stub = Stub({"trusted_proxy_hops": hops})
            headers = [("X-Forwarded-Proto", proto)] if proto else []
            with APP.test_request_context(
                "/", headers=headers, environ_overrides={"REMOTE_ADDR": remote}
            ):
                out = stub._proxy_says_https()
            cases.append({"remote": remote, "hops": hops, "proto": proto, "out": out})
    for proto in protos:
        for hops in HOPS:
            stub = Stub({"trusted_proxy_hops": hops})
            headers = [("X-Forwarded-Proto", proto)] if proto else []
            with APP.test_request_context(
                "/", headers=headers, environ_overrides={"REMOTE_ADDR": "127.0.0.1"}
            ):
                out = stub._proxy_says_https()
            cases.append(
                {"remote": "127.0.0.1", "hops": hops, "proto": proto, "out": out}
            )
    return cases


def record_hides(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    header_sets = [
        [],
        [("X-Forwarded-Proto", "https")],
        [("Forwarded", "for=1.2.3.4")],
        [("X-Real-Ip", "1.2.3.4")],
        [("X-Forwarded-For", "9.9.9.9")],
        [("X-Forwarded-For", "9.9.9.9"), ("X-Forwarded-Proto", "https")],
        [("X-Forwarded-For", ""), ("X-Forwarded-Proto", "https")],
        [("X-Forwarded-For", " , "), ("X-Real-Ip", "5.5.5.5")],
        [("X-Forwarded-Host", "example.com")],
        [("Via", "1.1 proxy")],
        [("Accept", "*/*")],
        [("X-Forwarded-For", ",")],
    ]
    for remote in ("127.0.0.1", "::1", "10.0.0.5", "junk", ""):
        for headers in header_sets:
            for hops in (0, 1, 2):
                stub = Stub({"trusted_proxy_hops": hops})
                with APP.test_request_context(
                    "/", headers=headers, environ_overrides={"REMOTE_ADDR": remote}
                ):
                    names = list(flask.request.headers.keys())
                    out = stub._proxy_hides_the_visitor()
                cases.append(
                    {
                        "remote": remote,
                        "hops": hops,
                        "headers": [list(pair) for pair in headers],
                        "names": names,
                        "xff": dict(headers).get("X-Forwarded-For", ""),
                        "out": out,
                    }
                )
    return cases


def record_bind_hosts() -> list[dict[str, Any]]:
    hosts = [*BIND_HOSTS, *tricky_strings(77, 80, 12)]
    out = []
    for host in hosts:
        out.append(
            {
                "host": host,
                "loopback": bind_host_is_loopback(host),
                "wildcard": bind_host_is_wildcard(host),
                "address_loopback": is_loopback_address(host),
            }
        )
    return out


def record_forwarding_names(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    for name in NAME_POOL:
        cases.append({"names": [name], "out": carries_forwarding_headers([name])})
    for _ in range(200):
        names = pick(rng, NAME_POOL, 0, 4)
        cases.append({"names": names, "out": carries_forwarding_headers(names)})
    return cases


def main() -> None:
    rng = random.Random(20260521)
    lists, allowed = record_lists_and_allowed(rng)
    data = {
        "forwarded_for": record_forwarded_for(rng),
        "client_ip": record_client_ip(rng),
        "lists": lists,
        "allowed": allowed,
        "https": record_https(rng),
        "hides": record_hides(rng),
        "bind_hosts": record_bind_hosts(),
        "forwarding_names": record_forwarding_names(rng),
    }
    write_vectors("web_access", data)


if __name__ == "__main__":
    main()
