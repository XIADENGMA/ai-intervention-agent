"""Record vectors for `web::headers`: the `after_request` hooks that put headers on every answer.

Sets:

- `security`: the headers of `add_security_headers` for a request target, a status and a nonce,
  with the cache policy of the static paths.
- `rate_limit`: the headers of `_aiia_add_rate_limit_headers` for a decision, a status and a
  `Retry-After` that another layer may have set.
- `vary`: the `Vary` lines that Flask-Compress leaves, for the lines that were there before.
  A request without `Accept-Encoding` gets no compression, so only the header work shows.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import flask  # noqa: E402
from flask_compress import Compress  # noqa: E402

from ai_intervention_agent.web_ui_rate_limiter import (  # noqa: E402
    WebUiRateLimiter,
    _LimitDecision,
)
from ai_intervention_agent.web_ui_security import SecurityMixin  # noqa: E402

# `Content-Type` and `Content-Length` belong to the body, not to these hooks.
BODY_HEADERS = {"content-type", "content-length"}


class Stub(SecurityMixin):
    """A `SecurityMixin` with the hook that adds the headers."""

    def __init__(self, app: flask.Flask) -> None:
        self.app = app
        self.network_security_config = {}


SECURITY_APP = flask.Flask("web_headers_security")
Stub(SECURITY_APP).setup_security_headers()

LIMIT_APP = flask.Flask("web_headers_limit")
WebUiRateLimiter(LIMIT_APP, default_limits=["60 per minute"])

VARY_APP = flask.Flask("web_headers_vary")
Compress(VARY_APP)

TARGETS = [
    "/",
    "/api/health",
    "/api/tasks?v=1",
    "/static/js/app.js",
    "/static/js/app.js?v=1",
    "/static/js/app.js?v=",
    "/static/js/app.js?v",
    "/static/js/app.js?v=0",
    "/static/js/app.js?v=%20",
    "/static/js/app.js?V=1",
    "/static/js/app.js?x=1&v=2",
    "/static/js/app.js?v=&v=1",
    "/static/js/app.js?v=1&v=",
    "/static/js/app.js?a=b%26v%3D1",
    "/static/js/",
    "/static/js",
    "/static/jsx/app.js",
    "/static/js/sub/dir/app.js?v=9",
    "/static/css/app.css",
    "/static/css/app.css?v=abc",
    "/static/locales/en.json",
    "/static/locales/en.json?v=1",
    "/static/lottie/a.json",
    "/static/lottie/a.json?v=1",
    "/static/lottie",
    "/static/",
    "/static/other/x.png",
    "/static/img/x.png?v=1",
    "/fonts/a.woff2",
    "/fonts/a.woff2?v=1",
    "/fonts",
    "/fonts/",
    "/sounds/a.mp3",
    "/sounds/",
    "/sounds",
    "/icons/a.png",
    "/icons/a.ico",
    "/icons/a.ICO",
    "/icons/a.ico?v=1",
    "/icons/sub/a.ico",
    "/icons/a.ico.png",
    "/icons/",
    "/icons",
    "/icons/.ico",
    "/favicon.ico",
    "/manifest.webmanifest",
    "/static%2Fjs/app.js",
    "/%73tatic/js/app.js",
    "/static/%6As/app.js",
    "/static/js%2Fapp.js",
    "/Static/js/app.js",
    "/STATIC/JS/app.js",
    "/static/js/%C3%A9.js",
    "/static/js/%E4%B8%AD.js?v=1",
    "/static/js/a.js?v=1#frag",
    "/static/lottie/../js/a.js",
    "/static/js/./a.js",
]
STATUSES = [
    200,
    201,
    204,
    206,
    301,
    302,
    304,
    399,
    400,
    401,
    403,
    404,
    405,
    413,
    429,
    500,
    503,
]
NONCES: list[str | None] = [
    None,
    "",
    "abcDEF123_-",
    "0123456789abcdef",
    "'; script-src *",
]


def headers_of(response: flask.Response, skip: set[str]) -> dict[str, str]:
    """The headers by lower-case name, sorted, because the order of lines does not matter."""
    return dict(
        sorted(
            (name.lower(), value)
            for name, value in response.headers
            if name.lower() not in skip
        )
    )


def record_security() -> list[dict[str, Any]]:
    cases = []
    for target in TARGETS:
        for status in STATUSES:
            nonce = NONCES[(len(target) + status) % len(NONCES)]
            cases.append(security_case(target, status, nonce))
    for nonce in NONCES:
        cases.append(security_case("/static/js/app.js", 200, nonce))
        cases.append(security_case("/", 404, nonce))
    return cases


def security_case(target: str, status: int, nonce: str | None) -> dict[str, Any]:
    with SECURITY_APP.test_request_context(target):
        if nonce is not None:
            flask.g.csp_nonce = nonce
        response = SECURITY_APP.process_response(flask.Response("x", status=status))
    return {
        "target": target,
        "status": status,
        "nonce": nonce,
        "out": headers_of(response, BODY_HEADERS),
    }


def record_rate_limit() -> list[dict[str, Any]]:
    decisions: list[tuple[int, int, int, int, bool] | None] = [
        None,
        (60, 59, 1_700_000_040, 37, True),
        (10, 0, 1_700_000_001, 1, True),
        (10, 0, 1_700_000_001, 1, False),
        (30, 0, 1_700_003_600, 3123, False),
        (1, 0, 0, 1, False),
        (5, 5, 1_700_000_000, 60, True),
    ]
    cases = []
    for decision in decisions:
        for status in (200, 204, 304, 403, 404, 429, 500):
            for preset in (None, "7", "", "120"):
                with LIMIT_APP.test_request_context("/x"):
                    if decision is not None:
                        limit, remaining, reset_at, retry_after, allowed = decision
                        flask.g._aiia_rate_limit_decision = _LimitDecision(
                            allowed=allowed,
                            limit=limit,
                            remaining=remaining,
                            reset_at=reset_at,
                            retry_after=retry_after,
                        )
                    response = flask.Response("x", status=status)
                    if preset is not None:
                        response.headers["Retry-After"] = preset
                    response = LIMIT_APP.process_response(response)
                cases.append(
                    {
                        "decision": None
                        if decision is None
                        else {
                            "limit": decision[0],
                            "remaining": decision[1],
                            "reset_at": decision[2],
                            "retry_after": decision[3],
                            "allowed": decision[4],
                        },
                        "status": status,
                        "retry_after_before": preset,
                        "out": headers_of(response, BODY_HEADERS),
                    }
                )
    return cases


def record_vary() -> list[dict[str, Any]]:
    before_lists: list[list[str]] = [
        [],
        [""],
        ["Cookie"],
        ["cookie, origin"],
        ["Accept-Encoding"],
        ["accept-encoding"],
        ["ACCEPT-ENCODING, Cookie"],
        ["Cookie, Accept-Encoding"],
        ["Origin", "Cookie"],
        ["Origin", "Accept-Encoding"],
        ["Accept-Encoding", "Origin"],
        ["", "Origin"],
        ["Origin", ""],
        ["*"],
        ["x-accept-encodingx"],
        ["Accept-Encoding-Extra"],
        [" Cookie "],
        ["Cookie", "Origin", "User-Agent"],
    ]
    cases = []
    for before in before_lists:
        for status in (200, 304, 404):
            with VARY_APP.test_request_context("/x"):
                response = flask.Response("x", status=status)
                for line in before:
                    response.headers.add("Vary", line)
                response = VARY_APP.process_response(response)
            cases.append(
                {
                    "before": before,
                    "status": status,
                    "out": response.headers.getlist("Vary"),
                }
            )
    return cases


def main() -> None:
    write_vectors(
        "web_headers",
        {
            "security": record_security(),
            "rate_limit": record_rate_limit(),
            "vary": record_vary(),
        },
    )


if __name__ == "__main__":
    main()
