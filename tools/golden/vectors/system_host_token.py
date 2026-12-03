"""Record vectors for the token helpers of `system.py`.

Four sets. `generated` is `secrets.token_urlsafe(32)` for fixed random bytes: the same bytes must
give the same text. `stamps` is `datetime.now(UTC).isoformat().replace("+00:00", "Z")` for fixed
clocks. `ages` is `_compute_age_seconds_from_iso` for many values against fixed clocks. `safe_ages`
is `_safe_token_age_seconds` for `network_security` sections that are good, short or damaged.

The clock is frozen by a `datetime` subclass in the namespace of `system.py`. A float time
becomes microseconds with the rounding of `datetime.fromtimestamp`, which the Rust clock follows.
"""

from __future__ import annotations

import logging
import secrets
import sys
from datetime import UTC, datetime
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

from ai_intervention_agent.web_ui_routes import system  # noqa: E402

# 2026-01-01 00:00:10 UTC, and variants with a fraction.
CLOCKS = [
    1767225610.0,
    1767225610.5,
    1767225610.999999,
    1767225610.0000004,
    1767225609.25,
]


def frozen(unix: float) -> type[datetime]:
    """A `datetime` whose `now` is `unix`."""

    class Frozen(datetime):
        @classmethod
        def now(cls, tz: Any = None) -> Any:
            return cls.fromtimestamp(unix, tz)

    return Frozen


def token_bytes_cases() -> list[bytes]:
    return [
        bytes(32),
        bytes([0xFF] * 32),
        bytes(range(32)),
        bytes(range(224, 256)),
        bytes([0xFB, 0xFF, 0xBF] * 10 + [0xFB, 0xFF]),
        bytes([0x3E] * 32),
        bytes([0x3F] * 32),
        bytes([0x7E, 0x7F] * 16),
        bytes([0xFA] * 32),
        bytes(range(0, 256, 8)),
        bytes([i * 7 % 256 for i in range(32)]),
    ]


def generated() -> list[dict[str, Any]]:
    out = []
    for raw in token_bytes_cases():
        with mock.patch.object(secrets, "token_bytes", lambda _n=None, raw=raw: raw):
            token = secrets.token_urlsafe(32)
        out.append({"bytes": raw.hex(), "token": token, "length": len(token)})
    return out


def stamps() -> list[dict[str, Any]]:
    out = []
    unix_times = [
        0.0,
        1.0,
        1700000000.0,
        1700000000.25,
        1700000000.000001,
        1767225600.0,
        1767225610.999999,
        1767225610.9999996,
        1767225610.5,
        4102444800.0,
        951782400.0,
        1709164800.0,
        1709251199.123456,
    ]
    for unix in unix_times:
        with mock.patch.object(system, "datetime", frozen(unix)):
            # The expression of `rotate_api_token`, on the frozen clock of the route module.
            stamp = system.datetime.now(UTC).isoformat().replace("+00:00", "Z")
        out.append({"unix": unix, "stamp": stamp})
    return out


AGE_VALUES: list[Any] = [
    "2026-01-01T00:00:00Z",
    "2026-01-01T00:00:00+00:00",
    "2026-01-01T00:00:00.000000Z",
    "2026-01-01T00:00:00.5Z",
    "2026-01-01T00:00:09.600000Z",
    "2026-01-01T00:00:10Z",
    "2026-01-01T00:00:10.5Z",
    "2026-01-01T00:00:10.500001Z",
    "2026-01-01T00:00:10.999999Z",
    "2026-01-01T00:00:11Z",
    "2026-01-01T00:00:11.5Z",
    "2026-01-01T00:00:12Z",
    "2026-01-02T00:00:00Z",
    "2025-12-31T23:59:59Z",
    "2026-01-01T01:00:00+01:00",
    "2026-01-01T00:00:00-05:00",
    "2025-12-31T19:00:00-05:00",
    "2026-01-01T05:30:00+05:30",
    "2026-01-01T00:00:00+00:00:30",
    "2026-01-01 00:00:00Z",
    "2026-01-01 00:00:00+00:00",
    "2026-01-01t00:00:00z",
    "2026-01-01T00:00:00z",
    "2026-01-01T00:00:00ZZ",
    "2026-01-01T00:00:00Z+00:00",
    "ZZZ",
    "Z",
    "2026-01-01T00:00:00",
    "2026-01-01",
    "2026-01-01Z",
    "20260101T000000Z",
    "20260101",
    "2026-W01-4",
    "2026-W01-4T00:00:00Z",
    "2026-001T00:00:00Z",
    "2026-01-01T24:00:00Z",
    "2026-01-01T23:59:60Z",
    "2026-13-01T00:00:00Z",
    "2026-02-30T00:00:00Z",
    "0001-01-01T00:00:00Z",
    "9999-12-31T23:59:59Z",
    "2026-01-01T00:00:00.1234567Z",
    "2026-01-01T00:00:00,5Z",
    "2026-01-01T00Z",
    "2026-01-01T0000Z",
    "2026-01-01T00:00Z",
    "2026-01-01T00:00:00 Z",
    " 2026-01-01T00:00:00Z",
    "2026-01-01T00:00:00Z ",
    "2026-01-01T00:00:00+0000",
    "2026-01-01T00:00:00+00",
    "2026-01-01T00:00:00 UTC",
    "٢٠٢٦-٠١-٠١T٠٠:٠٠:٠٠Z",
    "yesterday",
    "",
    " ",
    "not a time",
    "1767225600",
    None,
    0,
    1,
    1767225600,
    1767225600.5,
    True,
    False,
    [],
    ["2026-01-01T00:00:00Z"],
    {},
    {"a": 1},
]


def ages() -> list[dict[str, Any]]:
    out = []
    for unix in CLOCKS:
        with mock.patch.object(system, "datetime", frozen(unix)):
            for value in AGE_VALUES:
                out.append(
                    {
                        "now": unix,
                        "value": value,
                        "age": system._compute_age_seconds_from_iso(value),
                    }
                )
    return out


def safe_sections() -> list[dict[str, Any]]:
    good = "0123456789abcdef"
    stamp = "2026-01-01T00:00:00Z"
    return [
        {"api_token": good, "api_token_rotated_at": stamp},
        {"api_token": good + "x" * 27, "api_token_rotated_at": stamp},
        {"api_token": good[:15], "api_token_rotated_at": stamp},
        {"api_token": "", "api_token_rotated_at": stamp},
        {"api_token": "é" * 16, "api_token_rotated_at": stamp},
        {"api_token": "é" * 15, "api_token_rotated_at": stamp},
        {"api_token": "😀" * 16, "api_token_rotated_at": stamp},
        {"api_token": "😀" * 8, "api_token_rotated_at": stamp},
        {"api_token": good},
        {"api_token": good, "api_token_rotated_at": ""},
        {"api_token": good, "api_token_rotated_at": None},
        {"api_token": good, "api_token_rotated_at": 5},
        {"api_token": good, "api_token_rotated_at": "garbage"},
        {"api_token": good, "api_token_rotated_at": "2027-01-01T00:00:00Z"},
        {"api_token": 5, "api_token_rotated_at": stamp},
        {"api_token": None, "api_token_rotated_at": stamp},
        {"api_token": [good], "api_token_rotated_at": stamp},
        {"api_token": True, "api_token_rotated_at": stamp},
        {"api_token_rotated_at": stamp},
        {},
    ]


def safe_ages() -> list[dict[str, Any]]:
    out = []
    unix = CLOCKS[1]
    with mock.patch.object(system, "datetime", frozen(unix)):
        for section in safe_sections():
            fake = SimpleNamespace(get_network_security_config=lambda s=section: s)
            with mock.patch.object(system, "get_config", lambda f=fake: f):
                out.append(
                    {
                        "now": unix,
                        "section": section,
                        "age": system._safe_token_age_seconds(),
                    }
                )
    return out


def main() -> None:
    write_vectors(
        "system_host_token",
        {
            "generated": generated(),
            "stamps": stamps(),
            "ages": ages(),
            "safe_ages": safe_ages(),
        },
    )


if __name__ == "__main__":
    main()
