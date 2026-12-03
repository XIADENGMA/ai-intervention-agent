"""Record vectors for `web::routes::notify::{helpers, base_url}`.

Sets:

- `float`: `_float_even_when_too_big` of `notification.py` for a JSON value. The output is the
  `repr` of the float, or the name of the exception.
- `base_url`: `resolve_external_base_url()` of `server_config.py`, for the keys that it reads from
  the `[web_ui]`, `[mdns]` and `[network_security]` sections. Python's loader merges the defaults,
  so a section always holds every key. A case does the same.

Decision D1 is left out on purpose: a number that is not finite and an integer over 64 bits are
written as text, which `float()` also reads.
"""

from __future__ import annotations

import random
import sys
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, numeric_strings, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import server_config  # noqa: E402
from ai_intervention_agent.web_ui_routes.notification import (  # noqa: E402
    _float_even_when_too_big,
)

FLOATS: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    7,
    2**53,
    2**53 + 1,
    2**63 - 1,
    -(2**63),
    2**64 - 1,
    0.0,
    -0.0,
    1.5,
    -2.75,
    0.1,
    1e16,
    1e22,
    1e300,
    1.7976931348623157e308,
    5e-324,
    1e-5,
    123456789.123456789,
    "0",
    "1",
    "-1",
    " 2.5 ",
    "\t3\n",
    "+4",
    "1e3",
    "1E-2",
    ".5",
    "5.",
    "1_000",
    "1__0",
    "_1",
    "1_",
    "1_.5",
    "\u0661\u0662\u0663",
    "\uff11\uff12",
    "\u00a01\u00a0",
    "\u30001\u3000",
    "\u200b1",
    "inf",
    "-inf",
    "+Infinity",
    "INF",
    "nan",
    "-NaN",
    "1e999",
    "-1e999",
    "18446744073709551616",
    "1" + "0" * 400,
    "",
    " ",
    "x",
    "loud",
    "0x10",
    "1,5",
    "1 2",
    "--1",
    "1e",
    "e1",
    "1.2.3",
    "true",
    "None",
    "\u00e9",
    [],
    [1],
    ["1"],
    {},
    {"a": 1},
]


def record_floats(rng: random.Random) -> list[dict[str, Any]]:
    values = [*FLOATS, *numeric_strings(rng, 300), *tricky_strings(31, 60, 8)]
    for _ in range(100):
        values.append(rng.uniform(-1e6, 1e6))
        values.append(rng.randint(-(2**40), 2**40))
    cases = []
    for value in values:
        try:
            out: dict[str, Any] = {"ok": repr(_float_even_when_too_big(value))}
        except (TypeError, ValueError) as exc:
            out = {"error": type(exc).__name__}
        cases.append({"value": value, "out": out})
    return cases


class FakeConfig:
    def __init__(self, sections: dict[str, dict[str, Any]]) -> None:
        self.sections = sections

    def get_section(self, name: str) -> dict[str, Any]:
        return dict(self.sections.get(name, {}))


EXTERNAL = [
    "",
    "  ",
    "http://x.example",
    "https://x.example/",
    "https://x.example///",
    " https://x.example/a/ ",
    "HTTP://x.example",
    "Https://x.example",
    "ftp://x.example",
    "x.example",
    "http://",
    "http:///",
    "https://[::1]:9/",
    "http://x\u00e9.example",
    "\u3000https://x.example\u3000",
    "http://x.example/path?q=1#f",
    "//x.example",
]
BINDS = [
    "127.0.0.1",
    "0.0.0.0",
    "::",
    "::1",
    "192.168.1.5",
    "10.0.0.1",
    "fe80::1",
    "[::1]",
    "localhost",
    "LOCALHOST",
    "example.com",
    "",
    " ",
    "10.0.0.1 ",
    "\u00e9.example",
]
PORTS = [8080, 9000, 1, 65535, 0, -1, 70000]
ENABLED: list[Any] = [
    True,
    False,
    "auto",
    "AUTO",
    "true",
    "FALSE",
    " on ",
    "off",
    "yes",
    "no",
    "1",
    "0",
    "enabled",
    "disabled",
    "maybe",
    "",
    " ",
]
HOSTNAMES = [
    "ai.local",
    "ai",
    " ai.local ",
    "/ai/",
    "//ai.local//",
    " /ai/ ",
    "AI.LOCAL",
    "",
    "  ",
    "/",
    "ai.local.",
    "ai..",
    "foo.bar",
    "foo.bar.baz",
    "http://x",
    "a://b",
    "ai/x",
    "\u00e9.local",
    "ai\u3000",
    ".",
    ".local",
]


def sections(case: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {
        "web_ui": {
            "host": "web-host-is-not-read",
            "port": case["port"],
            "external_base_url": case["external_base_url"],
        },
        "mdns": {"enabled": case["mdns_enabled"], "hostname": case["mdns_hostname"]},
        "network_security": {"bind_interface": case["bind_interface"]},
    }


def record_base_urls(rng: random.Random) -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    base = {
        "external_base_url": "",
        "bind_interface": "127.0.0.1",
        "port": 8080,
        "mdns_enabled": "auto",
        "mdns_hostname": "ai.local",
    }
    cases.append(dict(base))
    for key, values in (
        ("external_base_url", EXTERNAL),
        ("bind_interface", BINDS),
        ("port", PORTS),
        ("mdns_enabled", ENABLED),
        ("mdns_hostname", HOSTNAMES),
    ):
        for value in values:
            cases.append({**base, key: value})
    for bind in BINDS:
        for enabled in ENABLED:
            cases.append({**base, "bind_interface": bind, "mdns_enabled": enabled})
    for bind in BINDS:
        for hostname in HOSTNAMES:
            cases.append(
                {
                    **base,
                    "bind_interface": bind,
                    "mdns_enabled": True,
                    "mdns_hostname": hostname,
                }
            )
    for _ in range(400):
        cases.append(
            {
                "external_base_url": rng.choice(EXTERNAL),
                "bind_interface": rng.choice(BINDS),
                "port": rng.choice(PORTS),
                "mdns_enabled": rng.choice(ENABLED),
                "mdns_hostname": rng.choice(HOSTNAMES),
            }
        )
    out = []
    for case in cases:
        fake = FakeConfig(sections(case))
        with mock.patch.object(server_config, "get_config", lambda fake=fake: fake):
            out.append({"in": case, "out": server_config.resolve_external_base_url()})
    return out


def main() -> None:
    rng = random.Random(20260603)
    data = {
        "float": record_floats(rng),
        "base_url": record_base_urls(rng),
    }
    write_vectors("notify_send_helpers", data)


if __name__ == "__main__":
    main()
