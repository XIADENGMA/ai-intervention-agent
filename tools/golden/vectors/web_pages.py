"""Record vectors for `web::pages`: the two templates and the Werkzeug error pages.

Sets:

- `not_found`: `render_template("not_found.html", request_path=..., csp_nonce=...)`.
- `sign_in`: `render_template("sign_in.html", ...)` for every state of the sign-in page.
- `errors`: `get_body()` of the Werkzeug exceptions that the Web UI answers with.
- `escape`: `markupsafe.escape`.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import tricky_strings, write_vectors
from flask import Flask, render_template
from markupsafe import escape
from werkzeug.exceptions import (
    BadRequest,
    Forbidden,
    InternalServerError,
    MethodNotAllowed,
    NotFound,
    RequestEntityTooLarge,
    SecurityError,
)

REPO = Path(__file__).resolve().parents[3]
APP = Flask(
    "web_pages_recorder",
    template_folder=str(REPO / "src" / "ai_intervention_agent" / "templates"),
)

PATHS = [
    "/",
    "/nope",
    "/a/b/c",
    "/a b",
    "/a<b>",
    "/a&b",
    "/a'b",
    '/a"b',
    "/a&amp;b",
    "/<script>alert(1)</script>",
    "/\u00e9\u4e2d\U0001f600",
    "/" + "x" * 300,
    "/a\nb",
    "/a\tb",
    "/{{ 7*7 }}",
    "/{% if 1 %}x{% endif %}",
    "/{# c #}",
    "/\u2028",
    "",
]
NONCES = ["", "AbC_-123xyz0987654", "n"]


def record_not_found() -> list[dict[str, Any]]:
    cases = []
    with APP.test_request_context():
        for path in [*PATHS, *tricky_strings(101, 30, 10)]:
            for nonce in NONCES:
                cases.append(
                    {
                        "path": path,
                        "nonce": nonce,
                        "out": render_template(
                            "not_found.html", request_path=path, csp_nonce=nonce
                        ),
                    }
                )
    return cases


def record_sign_in() -> list[dict[str, Any]]:
    cases = []
    with APP.test_request_context():
        for configured in (True, False):
            for can_make in (True, False):
                for port in (1, 8080, 8081, 65535):
                    for wait in (0, 1, 59, 60, 3600):
                        for nonce in NONCES:
                            cases.append(
                                {
                                    "configured": configured,
                                    "can_make": can_make,
                                    "port": port,
                                    "wait": wait,
                                    "nonce": nonce,
                                    "out": render_template(
                                        "sign_in.html",
                                        token_configured=configured,
                                        can_make_token_here=can_make,
                                        port=port,
                                        wait_seconds=wait,
                                        csp_nonce=nonce,
                                    ),
                                }
                            )
    return cases


def record_errors() -> list[dict[str, Any]]:
    cases = [
        {"page": "BadRequest", "description": None, "out": BadRequest().get_body()},
        {"page": "Forbidden", "description": None, "out": Forbidden().get_body()},
        {"page": "NotFound", "description": None, "out": NotFound().get_body()},
        {
            "page": "MethodNotAllowed",
            "description": None,
            "out": MethodNotAllowed().get_body(),
        },
        {
            "page": "PayloadTooLarge",
            "description": None,
            "out": RequestEntityTooLarge().get_body(),
        },
        {
            "page": "InternalServerError",
            "description": None,
            "out": InternalServerError().get_body(),
        },
    ]
    for text in [
        "Host 'example.com' is not trusted.",
        "Host 'a\"b<c>&d' is not trusted.",
        "line one\nline two",
        "",
        "Host '\u00e9\u4e2d' is not trusted.",
    ]:
        cases.append(
            {
                "page": "BadRequest",
                "description": text,
                "out": SecurityError(text).get_body(),
            }
        )
    return cases


def record_escape() -> list[dict[str, Any]]:
    texts = [
        "",
        "plain",
        "&",
        "<",
        ">",
        '"',
        "'",
        "&amp;",
        "a&b<c>d\"e'f",
        "\u00e9\u4e2d\U0001f600",
        *tricky_strings(102, 40, 12),
    ]
    return [{"text": text, "out": str(escape(text))} for text in texts]


def main() -> None:
    write_vectors(
        "web_pages",
        {
            "not_found": record_not_found(),
            "sign_in": record_sign_in(),
            "errors": record_errors(),
            "escape": record_escape(),
        },
    )


if __name__ == "__main__":
    main()
