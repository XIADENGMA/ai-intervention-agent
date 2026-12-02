"""Record vectors for `web_ui_validators.py`: the IP and network parser and the list validators.

Text inputs come from the generators in `_netgen.py`, which mutate valid addresses one edit at a
time. The `network_security` section as the config manager validates it is in `config_netsec.py`.
"""

from __future__ import annotations

import logging
import random
import sys
from ipaddress import ip_address, ip_network
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _netgen import JSON_VALUES, ip_texts, lists_of_ips
from _util import isolate_config, tricky_strings, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from ai_intervention_agent import web_ui_validators as v  # noqa: E402


def ip_parse_cases(texts: list[str]) -> list[dict[str, Any]]:
    out = []
    for text in texts:
        try:
            address = ip_address(text)
            shown = str(address)
            mapped = getattr(address, "ipv4_mapped", None)
            parsed = {
                "str": shown,
                "version": address.version,
                "mapped": None if mapped is None else str(mapped),
            }
        except ValueError:
            parsed = None
        try:
            network = str(ip_network(text, strict=False))
        except ValueError:
            network = None
        out.append({"in": text, "address": parsed, "network": network})
    return out


def network_cases(texts: list[str]) -> dict[str, Any]:
    rng = random.Random(7)
    inputs = [*JSON_VALUES, *texts[:1500], *tricky_strings(3, 100)]
    lists = [*lists_of_ips(5, 700, texts), *JSON_VALUES]
    hops = [
        *JSON_VALUES,
        3,
        4,
        7,
        8,
        9,
        10,
        -1,
        2**62,
        "3",
        " 3 ",
        3.0,
        3.5,
        [3],
        {"a": 3},
    ]
    hosts: list[Any] = [
        [],
        ["example.com"],
        [" example.com ", "example.com", "Example.com"],
        ["*.example.com", ".example.com", "a*b", "", " ", "\t"],
        ["host", 5, None, ["x"], {"a": 1}],
        ["a.b.c.d", "localhost", "[::1]", "127.0.0.1:8080"],
        ["ex ample.com", "ünicode.example", "😀"],
        *JSON_VALUES,
        *[
            [
                rng.choice(
                    ["a.com", " b.com", "*.c.com", ".d.com", "", " ", "a.com", 3]
                )
                for _ in range(rng.randint(1, 8))
            ]
            for _ in range(200)
        ],
    ]
    timeouts = [
        -(2**62),
        -3600,
        -1,
        0,
        1,
        5,
        9,
        10,
        11,
        239,
        240,
        3599,
        3600,
        3601,
        2**31,
    ]
    timeouts += [rng.randint(-100, 5000) for _ in range(200)]
    return {
        "validate_auto_resubmit_timeout": [
            {"in": t, "out": v.validate_auto_resubmit_timeout(t)} for t in timeouts
        ],
        "parse_bind_interface": [
            {"in": x, "out": v.parse_bind_interface(x)} for x in inputs
        ],
        "validate_bind_interface": [
            {"in": x, "out": v.validate_bind_interface(x)} for x in inputs
        ],
        "validate_network_cidr": [
            {"in": x, "out": v.validate_network_cidr(x)} for x in inputs
        ],
        # One entry at a time: the canonical form of each text, and which entries are dropped.
        "normalize_one": [
            {"in": t, "out": v.normalize_ip_entries([t], "f")} for t in texts
        ],
        "unusable_one": [
            {"in": x, "out": v.unusable_ip_entries([x])}
            for x in [*JSON_VALUES, *texts[:600]]
        ],
        "normalize_ip_entries": [
            {"in": x, "out": v.normalize_ip_entries(x, "f")}
            for x in lists
            if isinstance(x, list)
        ],
        "unusable_ip_entries": [
            {"in": x, "out": v.unusable_ip_entries(x)}
            for x in lists
            if isinstance(x, list)
        ],
        "validate_allowed_networks": [
            {"in": x, "out": v.validate_allowed_networks(x)} for x in lists
        ],
        "validate_allowed_networks_loopback": [
            {
                "in": x,
                "out": v.validate_allowed_networks(
                    x, non_list_fallback=v.LOOPBACK_ALLOWED_NETWORKS
                ),
            }
            for x in lists
        ],
        "validate_blocked_ips": [
            {"in": x, "out": v.validate_blocked_ips(x)} for x in lists
        ],
        "blocked_ips_problem": [
            {"in": x, "out": v.blocked_ips_problem(x)} for x in lists
        ],
        "validate_trusted_hosts": [
            {"in": x, "out": v.validate_trusted_hosts(x)} for x in hosts
        ],
        "validate_trusted_proxy_hops": [
            {"in": x, "out": v.validate_trusted_proxy_hops(x)} for x in hops
        ],
    }


def main() -> None:
    texts = ip_texts(1, 3500)
    data = {
        "ip_parse": ip_parse_cases(texts),
        "validators": network_cases(texts),
        "constants": {
            "VALID_BIND_INTERFACES": sorted(v.VALID_BIND_INTERFACES),
            "DEFAULT_BIND_INTERFACE": v.DEFAULT_BIND_INTERFACE,
            "LOOPBACK_ALLOWED_NETWORKS": v.LOOPBACK_ALLOWED_NETWORKS,
            "DEFAULT_ALLOWED_NETWORKS": v.DEFAULT_ALLOWED_NETWORKS,
            "DEFAULT_TRUSTED_PROXY_HOPS": v.DEFAULT_TRUSTED_PROXY_HOPS,
            "MAX_TRUSTED_PROXY_HOPS": v.MAX_TRUSTED_PROXY_HOPS,
        },
    }
    write_vectors("config_network", data)


main()
