"""Record vectors for `web::auth`: the rules of the token wall.

Sets:

- `public`: `is_public_path`.
- `presented`: `extract_presented_token` for an `Authorization` value and an `X-API-Token` value
  (`null` for a header that is absent).
- `token`: `token_matches` and `typed_token_matches` for a configured token and a presented text.
- `cookie`: `session_cookie_value`, `session_cookie_matches` and `session_cookie_name`.
- `credentials`: `credentials_match`.
- `clean_token`: the `_clean_api_token` of the configuration.
- `failures`: scripts for `SignInFailures`. A script lists the limits and the steps.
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

from ai_intervention_agent import web_ui_auth  # noqa: E402
from ai_intervention_agent.config_modules import network_security  # noqa: E402
from ai_intervention_agent.web_ui_auth import (  # noqa: E402
    SignInFailures,
    credentials_match,
    extract_presented_token,
    is_public_path,
    session_cookie_matches,
    session_cookie_name,
    session_cookie_value,
    token_matches,
    typed_token_matches,
)

# The cleaning logs warnings. The recorder does not need them.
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
network_security.logger = cast("Any", _QUIET)

TOKEN = "0123456789abcdef0123456789abcdef"
OTHER = "fedcba9876543210fedcba9876543210"
SHORT = "0123456789abcde"
EXACT_MIN = "0123456789abcdef"


def record_public() -> list[dict[str, Any]]:
    paths = [
        "",
        "/",
        "/favicon.ico",
        "/favicon.ico/",
        "/Favicon.ico",
        "/manifest.webmanifest",
        "/offline.html",
        "/notification-service-worker.js",
        "/api/health",
        "/api/health/",
        "/api/system/health",
        "/api/system/health/x",
        "/api/session",
        "/api/session/",
        "/api/sessions",
        "/api/tasks",
        "/api/system/rotate-api-token",
        "/static/css/",
        "/static/css/main.css",
        "/static/css",
        "/static/js/app.js",
        "/static/locales/en.json",
        "/static/lottie/x.json",
        "/static/other/x",
        "/static/",
        "/fonts/a.woff2",
        "/fonts",
        "/icons/icon.svg",
        "/icons/",
        "/sounds/a.mp3",
        "/sounds",
        "/Static/css/a.css",
        "static/css/a.css",
        "//static/css/a.css",
        "/static/css/../../api/tasks",
        "/static/css/%2e%2e/api",
        "/api/health?x=1",
        "/api/health\u00a0",
        "/\u0430pi/health",
        *tricky_strings(61, 60, 12),
    ]
    return [{"path": path, "out": is_public_path(path)} for path in paths]


def record_presented() -> list[dict[str, Any]]:
    auths: list[str | None] = [
        None,
        "",
        " ",
        "Bearer",
        "Bearer ",
        "Bearer  ",
        f"Bearer {TOKEN}",
        f"bearer {TOKEN}",
        f"BEARER {TOKEN}",
        f"  Bearer   {TOKEN}  ",
        f"Bearer\t{TOKEN}",
        f"Bearer{TOKEN}",
        f"Bearer {TOKEN} extra",
        f"Basic {TOKEN}",
        f"Token {TOKEN}",
        "Bearer \u00a0abc\u00a0",
        "Bearer \x85abc",
        "Bearer \u00e9",
        "\u00a0Bearer abc",
        "B\u00e9arer abc",
        "Bearer  \x1fabc\x1f",
        *tricky_strings(62, 20, 14),
    ]
    tokens: list[str | None] = [
        None,
        "",
        " ",
        TOKEN,
        f" {TOKEN} ",
        "\u00e9",
        "\x85a\x85",
    ]
    cases = []
    for auth in auths:
        for token in tokens:
            headers = {"Authorization": auth, "X-API-Token": token}
            cases.append(
                {
                    "authorization": auth,
                    "token": token,
                    "out": extract_presented_token(
                        cast("Any", {k: v for k, v in headers.items() if v is not None})
                    ),
                }
            )
    return cases


def record_token(rng: random.Random) -> list[dict[str, Any]]:
    configured_pool = [
        "",
        SHORT,
        EXACT_MIN,
        TOKEN,
        OTHER,
        TOKEN + "x",
        "k" * 16 + "\u00e9" * 4,
        "\u00e9" * 16,
        "\u4e2d" * 16,
        "\U0001f600" * 16,
        "a" * 255,
    ]
    presented_pool = [
        "",
        " ",
        SHORT,
        EXACT_MIN,
        TOKEN,
        OTHER,
        TOKEN + "x",
        TOKEN[:-1],
        f" {TOKEN} ",
        f"\t{TOKEN}\n",
        f"\u00a0{TOKEN}\u00a0",
        f"\x85{TOKEN}\x85",
        f"\x1f{TOKEN}\x1f",
        f"{TOKEN}\u4e2d",
        f"\u4e2d{TOKEN}",
        f"{TOKEN}\u20ac",
        f"\u0100{TOKEN}",
        f"{TOKEN}\U0001f600",
        "k" * 16 + "\u00e9" * 4,
        "k" * 16 + "\u00c3\u00a9" * 4,
        "\u00e9" * 16,
        "\u00c3\u00a9" * 8,
        "\u4e2d" * 16,
        "\u00e4\u00b8\u00ad" * 16,
        "\U0001f600" * 16,
        "\u00f0\u0178\u02dc\u20ac" * 16,
        "a" * 255,
        *tricky_strings(63, 40, 18),
    ]
    cases = []
    for configured in configured_pool:
        for presented in presented_pool:
            cases.append(
                {
                    "configured": configured,
                    "presented": presented,
                    "header": token_matches(configured, presented),
                    "typed": typed_token_matches(configured, presented),
                }
            )
    for _ in range(300):
        configured = rng.choice(configured_pool)
        presented = rng.choice([configured, configured + " ", " " + configured])
        cases.append(
            {
                "configured": configured,
                "presented": presented,
                "header": token_matches(configured, presented),
                "typed": typed_token_matches(configured, presented),
            }
        )
    return cases


def record_cookie() -> dict[str, list[dict[str, Any]]]:
    tokens = [
        TOKEN,
        OTHER,
        EXACT_MIN,
        "",
        "x",
        "\u00e9" * 16,
        "\u4e2d" * 20,
        "\U0001f600" * 16,
        "a" * 256,
        "a b" * 8,
    ]
    values = []
    for token in tokens:
        values.append({"token": token, "out": session_cookie_value(token)})
    matches = []
    cookies = [
        "",
        " ",
        "x",
        "\u00e9" * 64,
        *[session_cookie_value(t) for t in tokens],
        *[session_cookie_value(t).upper() for t in tokens[:3]],
        *[session_cookie_value(t)[:-1] for t in tokens[:3]],
        *[session_cookie_value(t) + "0" for t in tokens[:3]],
        *[f" {session_cookie_value(t)}" for t in tokens[:3]],
    ]
    for token in tokens:
        for cookie in cookies:
            matches.append(
                {
                    "token": token,
                    "cookie": cookie,
                    "out": session_cookie_matches(token, cookie),
                }
            )
    names = [
        {"port": port, "out": session_cookie_name(port)}
        for port in (0, 1, 80, 8080, 8081, 65535)
    ]
    return {"values": values, "matches": matches, "names": names}


def record_credentials() -> list[dict[str, Any]]:
    cookie = session_cookie_value(TOKEN)
    other_cookie = session_cookie_value(OTHER)
    cases = []
    for configured in ("", SHORT, TOKEN, OTHER):
        for header in ("", TOKEN, OTHER, SHORT, " " + TOKEN):
            for jar in ("", cookie, other_cookie, "junk"):
                cases.append(
                    {
                        "configured": configured,
                        "header": header,
                        "cookie": jar,
                        "out": credentials_match(configured, header, jar),
                    }
                )
    return cases


def record_clean_token(rng: random.Random) -> list[dict[str, Any]]:
    pieces = [
        "a",
        "b",
        "0",
        "9",
        " ",
        "\t",
        "\n",
        "\r",
        "\x0b",
        "\x0c",
        "\x1c",
        "\x1f",
        "\x00",
        "\x7f",
        "\x85",
        "\xa0",
        "\u2003",
        "\u3000",
        "\u200b",
        "\u00e9",
        "\u4e2d",
        "\U0001f600",
    ]
    raws = [
        "",
        " ",
        "short",
        EXACT_MIN,
        SHORT,
        TOKEN,
        f" {TOKEN} ",
        f"{TOKEN[:8]} {TOKEN[8:]}",
        f"{TOKEN}\n",
        "x" * 255,
        "x" * 256,
        "x" * 257,
        "x" * 300,
        "\u00e9" * 300,
        "ab " * 100,
        "a\x00" * 16,
        "\u200b" * 16,
        "\U0001f600" * 300,
    ]
    for _ in range(300):
        length = rng.choice([0, 3, 10, 15, 16, 17, 40, 255, 256, 257, 270])
        raws.append("".join(rng.choice(pieces) for _ in range(length)))
    return [{"raw": raw, "out": network_security._clean_api_token(raw)} for raw in raws]


def run_script(script: dict[str, Any]) -> list[float]:
    clock = [0.0]
    original = web_ui_auth.MAX_TRACKED_CLIENTS
    web_ui_auth.MAX_TRACKED_CLIENTS = script["max_tracked"]
    try:
        table = SignInFailures(
            max_failures=script["max_failures"],
            window_seconds=script["window"],
            clock=lambda: clock[0],
        )
        waits = []
        for op, arg in script["steps"]:
            if op == "fail":
                table.record_failure(arg)
            elif op == "clear":
                table.clear(arg)
            elif op == "advance":
                clock[0] += arg
            elif op == "wait":
                waits.append(table.wait_seconds(arg))
            else:
                raise AssertionError(op)
        return waits
    finally:
        web_ui_auth.MAX_TRACKED_CLIENTS = original


def record_failures(rng: random.Random) -> list[dict[str, Any]]:
    clients = ["a", "b", "c", "d", "e", "f"]
    advances = [0.0, 0.25, 0.5, 1.0, 3.25, 7.0, 9.999, 10.0, 11.0, 30.0, 61.0]
    scripts = []
    for _ in range(260):
        script: dict[str, Any] = {
            "max_failures": rng.choice([1, 2, 3, 10]),
            "window": rng.choice([10.0, 60.0, 0.5]),
            "max_tracked": rng.choice([1, 2, 3, 4, 1024]),
            "steps": [],
        }
        for _ in range(rng.randint(5, 60)):
            kind = rng.choices(
                ["fail", "wait", "advance", "clear"], weights=[10, 8, 6, 1]
            )[0]
            if kind == "advance":
                script["steps"].append(["advance", rng.choice(advances)])
            else:
                script["steps"].append([kind, rng.choice(clients)])
        script["out"] = run_script(script)
        scripts.append(script)
    return scripts


def main() -> None:
    rng = random.Random(8)
    data: dict[str, Any] = {
        "public": record_public(),
        "presented": record_presented(),
        "token": record_token(rng),
        "cookie": record_cookie(),
        "credentials": record_credentials(),
        "clean_token": record_clean_token(rng),
        "failures": record_failures(rng),
    }
    write_vectors("web_auth", data)


if __name__ == "__main__":
    main()
