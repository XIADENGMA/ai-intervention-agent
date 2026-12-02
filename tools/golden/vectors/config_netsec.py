"""Record vectors for the `network_security` rules of the config manager.

Covers the section as the manager validates it, the two token cleaners, the manager's own bool
coercion, and the check that `datetime.fromisoformat` accepts a time stamp. The IP and list
validators of `web_ui_validators.py` are in `config_network.py`.
"""

from __future__ import annotations

import logging
import random
import sys
from datetime import datetime
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _netgen import JSON_VALUES, ip_texts, lists_of_ips, mutate
from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from ai_intervention_agent import web_ui_validators as v  # noqa: E402
from ai_intervention_agent.config_manager import (  # noqa: E402
    ConfigManager,
    config_manager,
)
from ai_intervention_agent.config_modules import network_security as ns  # noqa: E402


def section_inputs() -> tuple[list[Any], list[Any], list[Any], list[Any]]:
    """Raw sections, and the token, time stamp and flag values that they are built from."""
    rng = random.Random(13)
    texts = ip_texts(17, 400)
    tokens = [
        "",
        " ",
        "short",
        "a" * 15,
        "a" * 16,
        "a" * 17,
        "a" * 255,
        "a" * 256,
        "a" * 257,
        "a" * 400,
        "  " + "b" * 20 + "  ",
        "c" * 8 + " " + "c" * 8,
        "c" * 8 + "\t" + "c" * 8,
        "d" * 20 + "\n",
        "e" * 10 + "\x00" + "e" * 10,
        "f" * 10 + "\u00a0" + "f" * 10,
        "g" * 10 + "\u3000" + "g" * 10,
        "h" * 10 + "\x1c" + "h" * 10,
        "i" * 10 + "\x85" + "i" * 10,
        "j" * 10 + "\x7f" + "j" * 10,
        "ключ" * 5,
        "😀" * 20,
        "😀" * 300,
        "k" * 300 + " " + "k" * 10,
        None,
        True,
        0,
        12345,
        1.5,
        [],
        ["x" * 20],
        {},
        {"a": "b"},
    ]
    stamps = [
        "",
        " ",
        "2024-01-01T00:00:00Z",
        "2024-01-01T00:00:00+00:00",
        " 2024-01-01T00:00:00Z ",
        "2024-01-01T00:00:00",
        "2024-01-01T00:00:00+08:00",
        "2024-01-01T00:00:00z",
        "2024-01-01T00:00:00.123456Z",
        "2024-13-01T00:00:00Z",
        "2024-02-30T00:00:00Z",
        "2024-01-01Z",
        "2024-01-01+00:00",
        "20240101T000000Z",
        "garbage Z",
        "Z",
        "+00:00",
        "2024-01-01T24:00:00Z",
        "2024-01-01 00:00:00Z",
        "2024-01-01T00:00:00ZZ",
        "2024-01-01T00:00:00+00:00Z",
        None,
        True,
        5,
        1.5,
        [],
        {},
    ]
    binds: list[Any] = [
        *JSON_VALUES,
        *texts[:150],
        "0.0.0.0",
        " 0.0.0.0 ",
        "127.0.0.1",
        "::1",
        "::",
        "localhost",
        "LOCALHOST",
        "192.168.1.5",
        "::FFFF:1.2.3.4",
        "FE80::0:1%eth0",
        "2001:DB8:0:0:0:0:0:1",
        "[::1]",
        "example.com",
    ]
    flags = [
        None,
        True,
        False,
        0,
        1,
        2,
        0.0,
        0.5,
        "",
        " ",
        "yes",
        "no",
        "off",
        "on",
        "y",
        "n",
        "x",
        "TRUE",
        " False ",
        [],
        [0],
        {},
        {"a": 1},
    ]
    out: list[Any] = [{}, [], None, "x", 5, {"network_security": {}}]
    for _ in range(600):
        raw: dict[str, Any] = {}
        if rng.random() < 0.7:
            raw["bind_interface"] = rng.choice(binds)
        if rng.random() < 0.6:
            raw["allowed_networks"] = rng.choice(
                [*lists_of_ips(rng.randint(0, 10**6), 3, texts), *JSON_VALUES]
            )
        if rng.random() < 0.5:
            raw["blocked_ips"] = rng.choice(
                [*lists_of_ips(rng.randint(0, 10**6), 3, texts), *JSON_VALUES]
            )
        if rng.random() < 0.4:
            raw["trusted_hosts"] = rng.choice(
                [["a.com"], [" b.com ", "b.com"], ["*.c"], [1], [], "x", None]
            )
        if rng.random() < 0.4:
            raw["trusted_proxy_hops"] = rng.choice(
                [0, 1, 2, 8, 9, -1, True, "2", 2.0, None]
            )
        if rng.random() < 0.5:
            raw["access_control_enabled"] = rng.choice(flags)
        if rng.random() < 0.25:
            raw["enable_access_control"] = rng.choice(flags)
        if rng.random() < 0.5:
            raw["api_token"] = rng.choice(tokens)
        if rng.random() < 0.5:
            raw["api_token_rotated_at"] = rng.choice(stamps)
        if rng.random() < 0.15:
            raw["unknown_key"] = rng.choice(JSON_VALUES)
        keys = list(raw)
        rng.shuffle(keys)
        out.append({key: raw[key] for key in keys})
    return out, tokens, stamps, flags


def iso_samples() -> list[str]:
    """Strings for `datetime.fromisoformat`: valid shapes first, then one or two edits."""
    rng = random.Random(23)
    dates = [
        "2024-01-01",
        "20240101",
        "2024-W01-1",
        "2024W011",
        "2024-W01",
        "2024W01",
        "2024-W53-7",
        "2020-W53-7",
        "2026-W53",
        "0001-01-01",
        "9999-12-31",
        "9999-W52-7",
        "9999-W53",
        "0000-01-01",
        "2024-02-29",
        "2023-02-29",
        "2024-13-01",
        "2024-00-10",
        "2024-01-32",
        "2024-1-1",
        "2024/01/01",
        "2024-01",
        "2024",
        "2024-001",
        "2024001",
        "-001-01-01",
        "٢٠٢٤-01-01",
    ]
    seps = ["T", " ", "t", "x", "", "é", "😀", "-", "W", "T "]
    times = [
        "",
        "00",
        "00:00",
        "00:00:00",
        "12:34:56",
        "12:34:56.7",
        "12:34:56.789",
        "12:34:56.123456",
        "12:34:56.1234567",
        "12:34:56,5",
        "1234",
        "123456",
        "123456.5",
        "12:3456",
        "1234:56",
        "23:59:59",
        "24:00",
        "24:00:00",
        "12:60",
        "12:00:60",
        "1:00",
        "12",
        "12:",
        "12:34:",
        "12:34:56:",
        "12:34:56.",
        "12.5",
        "٠٠:٠٠",
    ]
    zones = [
        "",
        "Z",
        "+00:00",
        "-00:00",
        "+0000",
        "+00",
        "+05:30",
        "-08:00",
        "+23:59",
        "+24:00",
        "-24:00",
        "+23:59:59",
        "+23:59:59.999999",
        "+00:00:00.5",
        "+00:00.5",
        "+99",
        "+1",
        "+",
        "-",
        "+00:0",
        "+00:000",
        "+00:00 ",
        " +00:00",
        "+00:00Z",
        "ZZ",
        "Z+00:00",
        "+ 00:00",
        "+00:00:",
    ]
    out: dict[str, None] = {}
    for date in dates:
        for sep in seps[:4]:
            for time_text in times[:6]:
                for zone in ["", "Z", "+00:00"]:
                    out[date + sep + time_text + zone] = None
    for _ in range(5500):
        text = (
            rng.choice(dates) + rng.choice(seps) + rng.choice(times) + rng.choice(zones)
        )
        for _ in range(rng.choice([0, 0, 1, 2])):
            text = mutate(rng, text)
        out[text] = None
    for text in [
        "",
        "1",
        "123456",
        "1234567",
        "2024-01-0",
        "2024-01-011",
        "2024-01-01T",
        "2024-01-01\x0012:34:56+00:00",
        "2024-01-01T12:34:56\x00+00:00",
        "2024-01-01T12:34:56+00:00\x00",
        "2024-01-01T12:34:56.+00:00",
        "2024-01-01T12:34.+00:00",
        "2024-01-01T12.+00:00",
        "2024-01-01T12:34:56,+00:00",
        "2024-01-01T12:34:56.5+00:00",
        "2024-01-01T12:34:56 +00:00",
    ]:
        out[text] = None
    return list(out)


def valid_iso(text: str) -> bool:
    try:
        datetime.fromisoformat(text)
    except (ValueError, TypeError):
        return False
    return True


def main() -> None:
    sections, tokens, stamps, flags = section_inputs()
    data = {
        "validate_network_security_config": [
            {"in": raw, "out": v.validate_network_security_config(raw)}
            for raw in sections
        ],
        "manager_network_security": [
            {"in": raw, "out": config_manager._validate_network_security_config(raw)}
            for raw in sections
        ],
        "clean_api_token": [{"in": t, "out": ns._clean_api_token(t)} for t in tokens],
        "clean_token_rotated_at": [
            {"in": s, "out": ns._clean_token_rotated_at(s)} for s in stamps
        ],
        "manager_coerce_bool": [
            {"in": [x, default], "out": ConfigManager._coerce_bool(x, default)}
            for x in [*flags, *JSON_VALUES]
            for default in (True, False)
        ],
        "fromisoformat": [{"in": t, "out": valid_iso(t)} for t in iso_samples()],
    }
    write_vectors("config_netsec", data)


main()
