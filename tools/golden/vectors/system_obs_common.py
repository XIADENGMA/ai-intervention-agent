"""Record the small helpers that health, metrics and recent-logs lean on.

Five sets, each a list of inputs with what Python answers:

* `round`: `round(x, n)` on floats. The Rust port has no `round` that decides a tie on the exact
  binary value, so it writes one. The inputs are exact ties (`0.125` at two digits), the floats
  on both sides of a tie, values that are one step from a power of two, and the odd ones (`-0.0`,
  `inf`, `nan`, the smallest subnormal). Floats go in and out as the hex of their 8 bytes, so a
  one-bit difference shows and `nan` has one name.
* `age`: `_compute_age_seconds_from_iso` with the clock of `datetime.now` fixed. The stamps are
  written in the forms that `fromisoformat` takes, with and without an offset, in the past and
  in the future, and as broken text.
* `token`: `_safe_token_age_seconds` for tokens around the 16 character line, counted in code
  points and not in bytes, and for the same stamps.
* `env`: `_safe_web_ui_env_overrides` for the three variables with white space of every kind.
* `limit`: the `limit` query of `GET /api/system/recent-logs`. The real view runs in the test
  client with the ring replaced by a fake that returns as many lines as it was asked for, so the
  `count` of the answer is the limit that the view chose.
"""

from __future__ import annotations

import math
import os
import random
import struct
from datetime import UTC, datetime, timedelta, timezone
from types import SimpleNamespace
from typing import Any
from urllib.parse import quote, quote_plus

from _util import SPACES, isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import enhanced_logging  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402

NOW = 1_700_000_000.0
MISSING = object()


def bits(value: float) -> str:
    """The 8 bytes of a float as hex. Every `nan` is one name."""
    if math.isnan(value):
        return "nan"
    return struct.pack(">d", value).hex()


def patched(patches: list[tuple[Any, str, Any]]) -> Any:
    """Put `patches` in place and give back what restores them."""
    saved = [
        (target, name, vars(target).get(name, MISSING)) for target, name, _ in patches
    ]
    for target, name, value in patches:
        setattr(target, name, value)

    def restore() -> None:
        for target, name, old in saved:
            if old is MISSING:
                delattr(target, name)
            else:
                setattr(target, name, old)

    return restore


def round_values(rng: random.Random) -> list[tuple[float, int]]:
    """Each input with the number of digits that it is rounded to."""
    values: list[float] = [
        0.0,
        -0.0,
        math.inf,
        -math.inf,
        math.nan,
        5e-324,
        -5e-324,
        1e-10,
        -1e-10,
        0.0004,
        -0.0004,
        0.0005,
        -0.0005,
        0.0015,
        0.0025,
        1.005,
        1.0005,
        2.675,
        0.125,
        0.375,
        0.625,
        0.875,
        -0.125,
        -2.5,
        2.5,
        0.5,
        1.5,
        float(2**51) + 0.5,
        float(2**52),
        float(2**53),
        1e15 + 0.3,
        1e16,
        1e300,
        123456789.123456789,
        0.30000000000000004,
        0.1 + 0.2,
        86400.0005,
        99999.9995,
    ]
    pairs = [(value, digits) for value in values for digits in (0, 1, 2, 3, 6)]
    for digits in (1, 2, 3):
        for _ in range(50):
            odd = 2 * rng.randint(0, 10**6) + 1
            tie = odd / 2 ** (digits + 1)
            whole = float(rng.randint(0, 10**9))
            for base in (tie, whole + tie, -tie):
                pairs.append((base, digits))
                pairs.append((math.nextafter(base, math.inf), digits))
                pairs.append((math.nextafter(base, -math.inf), digits))
    for _ in range(300):
        pairs.append((rng.uniform(-1e6, 1e6), rng.choice([1, 2, 3])))
        pairs.append(
            (round(rng.uniform(0, 1e5), rng.randint(0, 6)), rng.choice([2, 3]))
        )
        pairs.append((rng.random() * 10 ** rng.randint(-8, 15), rng.choice([2, 3])))
        pairs.append(
            (rng.uniform(0, 1e7) + rng.choice([0.0005, 0.0015, 0.005, 0.015]), 3)
        )
    return pairs


def round_cases(rng: random.Random) -> list[dict[str, Any]]:
    return [
        {
            "x": bits(value),
            "shown": repr(value),
            "digits": digits,
            "out": bits(round(value, digits)),
        }
        for value, digits in round_values(rng)
    ]


def stamps(rng: random.Random, now: float) -> list[str]:
    """Stamps near `now`, in the forms that `fromisoformat` takes and in forms it refuses."""
    out: list[str] = []
    zones = [
        UTC,
        timezone(timedelta(hours=8)),
        timezone(timedelta(hours=-5, minutes=-30)),
        timezone(timedelta(hours=14)),
        timezone(timedelta(hours=5, minutes=45)),
    ]
    deltas = [0.0, 0.4, -0.4, 0.6, -0.6, 1.0, -1.0, 1.5, -1.5, 59.999, 3600.0, 86400.0]
    deltas += [-86400.0 * 365.25 * 10, 86400.0 * 365.25 * 3, 1e9, -1e9]
    deltas += [rng.uniform(-1e9, 1e9) for _ in range(12)]
    for delta in deltas:
        moment = datetime.fromtimestamp(now - delta, UTC)
        zone = rng.choice(zones)
        local = moment.astimezone(zone)
        out += [
            moment.isoformat(),
            moment.strftime("%Y-%m-%dT%H:%M:%SZ"),
            moment.isoformat().replace("+00:00", "Z"),
            moment.isoformat(timespec="milliseconds").replace("+00:00", "Z"),
            local.isoformat(),
            local.isoformat(timespec="seconds"),
            moment.replace(tzinfo=None).isoformat(),
            moment.strftime("%Y%m%dT%H%M%SZ"),
            moment.strftime("%Y-%m-%d %H:%M:%SZ"),
            moment.strftime("%Y-%m-%dT%H:%M:%Sz"),
            moment.strftime("%Y-%m-%dT%H:%M:%SZZ"),
            moment.strftime("%Y-%m-%dT%H:%M:%S.%fZ"),
            moment.strftime("%Y-%m-%dT%H:%MZ"),
            moment.strftime("%Y-%m-%dT%HZ"),
        ]
    out += [
        "",
        " ",
        "Z",
        "2026-01-15",
        "2026-01-15Z",
        "2026-01-15T00:00:00",
        "2026-01-15T00:00:00+00:00",
        "2026-01-15T00:00:00Z",
        "2026-01-15T00:00:00.123456789Z",
        "2026-W03-4T10:00:00Z",
        "2026-015T10:00:00Z",
        "0001-01-01T00:00:00Z",
        "0001-01-01T00:00:00+14:00",
        "9999-12-31T23:59:59Z",
        "9999-12-31T23:59:59-14:00",
        "2026-13-01T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2023-11-14T22:13:20Z",
        "2023-11-14T22:13:20.5Z",
        "2023-11-14T22:13:21Z",
        "2023-11-14T22:13:20+00:00",
        "2023-11-14T22:13:20+0000",
        "2023-11-14T22:13:20 +00:00",
        " 2023-11-14T22:13:20Z",
        "2023-11-14T22:13:20Z ",
        "\u0662\u0660\u0662\u0663-11-14T22:13:20Z",
        "2023-11-14T22:13:20\u00e9Z",
    ]
    out += tricky_strings(rng.randint(0, 10**6), 25, 30)
    return out


def with_clock(now: float) -> Any:
    """Fix `datetime.now` in the module under test to `now`."""
    return patched(
        [
            (
                S,
                "datetime",
                SimpleNamespace(
                    now=lambda tz: datetime.fromtimestamp(now, tz),
                    fromisoformat=datetime.fromisoformat,
                ),
            )
        ]
    )


def age_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    for now in (NOW, NOW + 0.123456, NOW + 0.5, NOW + 0.9999995, NOW + 86400.25):
        restore = with_clock(now)
        try:
            for stamp in stamps(rng, now):
                cases.append(
                    {
                        "now": now,
                        "stamp": stamp,
                        "out": S._compute_age_seconds_from_iso(stamp),
                    }
                )
        finally:
            restore()
    return cases


def token_texts(rng: random.Random) -> list[str]:
    texts = [
        "",
        "a",
        "x" * 15,
        "x" * 16,
        "x" * 17,
        "x" * 64,
        "\u4e2d" * 5,
        "\u4e2d" * 15,
        "\u4e2d" * 16,
        "\U0001f600" * 15,
        "\U0001f600" * 16,
        "e\u0301" * 8,
        "e\u0301" * 7 + "e",
        " " * 16,
        "a\u00a0" * 8,
        "\u0663" * 16,
        "line\nbreak-token-16",
    ]
    texts += [
        "".join(rng.choice("abcXYZ019-_\u4e2d\u00e9\U0001f600") for _ in range(n))
        for n in (10, 14, 15, 16, 17, 20, 40)
        for _ in range(3)
    ]
    return texts


def token_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    restore_clock = with_clock(NOW)
    try:
        stamp_pool = stamps(rng, NOW)
        for token in token_texts(rng):
            for stamp in [*rng.sample(stamp_pool, 6), "2023-11-14T22:13:20Z", ""]:
                section = {"api_token": token, "api_token_rotated_at": stamp}
                restore = patched(
                    [
                        (
                            S,
                            "get_config",
                            lambda section=section: SimpleNamespace(
                                get_network_security_config=lambda: section
                            ),
                        )
                    ]
                )
                try:
                    out = S._safe_token_age_seconds()
                finally:
                    restore()
                cases.append({"token": token, "stamp": stamp, "out": out})
    finally:
        restore_clock()
    return cases


ENV_NAMES = [
    "AI_INTERVENTION_AGENT_WEB_UI_HOST",
    "AI_INTERVENTION_AGENT_WEB_UI_PORT",
    "AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE",
]


def env_value(rng: random.Random) -> str | None:
    roll = rng.random()
    if roll < 0.25:
        return None
    if roll < 0.35:
        return ""
    if roll < 0.55:
        return rng.choice(SPACES) * rng.randint(1, 3)
    core = rng.choice(
        ["0.0.0.0", "127.0.0.1", "9000", "zh-CN", "en", "x y", "\u4e2d\u6587"]
    )
    if roll < 0.8:
        return rng.choice(SPACES) + core + rng.choice(SPACES)
    return rng.choice([*tricky_strings(rng.randint(0, 10**6), 4, 10), core])


def env_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    for _ in range(300):
        given: dict[str, str | None] = {name: env_value(rng) for name in ENV_NAMES}
        saved = {name: os.environ.get(name) for name in ENV_NAMES}
        try:
            for name, value in given.items():
                os.environ.pop(name, None)
                if value is not None:
                    os.environ[name] = value
            out = S._safe_web_ui_env_overrides()
        except ValueError:
            continue
        finally:
            for name, old in saved.items():
                os.environ.pop(name, None)
                if old is not None:
                    os.environ[name] = old
        cases.append({"env": given, "out": out})
    return cases


def limit_queries(rng: random.Random) -> list[str]:
    values = [
        "",
        "1",
        "2",
        "49",
        "50",
        "51",
        "199",
        "200",
        "201",
        "0",
        "-1",
        "-0",
        "+5",
        "+0",
        " 7",
        "7 ",
        " 7 ",
        "1_0",
        "1__0",
        "_1",
        "1_",
        "1_0_0",
        "\u0663",
        "\u0665\u0660",
        "\uff15\uff10",
        "\u06f5\u06f0",
        "1e2",
        "10.0",
        "10.",
        ".5",
        "0x10",
        "0b11",
        "0o17",
        "007",
        "0" * 40 + "200",
        "0" * 40 + "201",
        "9" * 30,
        "9" * 5000,
        "\u00a05",
        "\u20035",
        "5\u3000",
        "\x1c5",
        "5\x1f",
        "\x855",
        "5\n",
        "\t5\t",
        "nan",
        "inf",
        "one",
        "1 2",
        "5\x00",
        "\u200b5",
        "5\u200b",
        "\u00bd",
        "\u2460",
        "\u0968",
        "\u00b2",
    ]
    values += tricky_strings(rng.randint(0, 10**6), 40, 6)
    values += [str(rng.randint(-5, 260)) for _ in range(40)]
    queries = []
    for value in values:
        queries.append("limit=" + quote(value, safe=""))
        if rng.random() < 0.4:
            queries.append("limit=" + quote_plus(value))
    queries += [
        "",
        "limit",
        "limit=",
        "limit=&limit=7",
        "limit=7&limit=900",
        "limit=900&limit=7",
        "x=1&limit=7",
        "limit=7&x=1",
        "LIMIT=7",
        "Limit=7",
        "limit[]=7",
        "limit%5B%5D=7",
        "lim%69t=7",
        "limit=%ff",
        "limit=7%ff",
        "limit=%e2%82%ac5",
        "limit=5%00",
        "limit=+5",
        "limit=%205",
        "limit=5%20",
        "limit=5&&limit=6",
        "&limit=5",
        "limit=5&",
        ";limit=7",
        "limit=7;x=1",
        "limit==7",
        "limit=7=8",
        "=7",
        "limit=%",
        "limit=%4",
        "limit=%zz7",
    ]
    return queries


def limit_cases(client: Any, rng: random.Random) -> list[dict[str, Any]]:
    cases = []

    def fake_get_recent_logs(limit: int | None = None) -> list[dict[str, int]]:
        return [{"i": i} for i in range(limit or 0)]

    restore = patched([(enhanced_logging, "get_recent_logs", fake_get_recent_logs)])
    try:
        for query in limit_queries(rng):
            path = "/api/system/recent-logs" + ("?" + query if query else "")
            response = client.get(path, environ_overrides={"REMOTE_ADDR": "127.0.0.1"})
            body = response.get_json()
            cases.append(
                {
                    "query": query,
                    "status": response.status_code,
                    "count": body["count"] if body and "count" in body else None,
                }
            )
    finally:
        restore()
    return cases


def main() -> None:
    ui = WebFeedbackUI(prompt="", predefined_options=[], host="127.0.0.1", port=8081)
    setattr(ui.limiter, "enabled", False)  # noqa: B010
    client = ui.app.test_client()
    rng = random.Random(14009)
    write_vectors(
        "system_obs_common",
        {
            "round": round_cases(rng),
            "age": age_cases(rng),
            "token": token_cases(rng),
            "env": env_cases(rng),
            "limit": limit_cases(client, rng),
        },
    )


if __name__ == "__main__":
    main()
