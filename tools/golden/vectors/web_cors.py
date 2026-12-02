"""Record vectors for `web::cors`: what Flask-CORS answers with the origin list of the Web UI.

One set, `answers`: a bind host and a port give the origin list exactly as `WebFeedbackUI.__init__`
builds it. A request is a method and the four headers that Flask-CORS reads. The answer is the
`Access-Control-*` headers and the `Vary` lines, sorted. `Vary: Origin` is a line of its own
because Flask-CORS adds lines and does not join them.
"""

from __future__ import annotations

import random
import re
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import flask  # noqa: E402
from flask_cors import CORS  # noqa: E402

HOSTS = [
    ("127.0.0.1", 8081),
    ("localhost", 8081),
    ("::1", 8081),
    ("0.0.0.0", 8081),
    ("192.168.1.5", 9000),
    ("my.host.local", 80),
    ("MyHost.Example", 8081),
    ("[::]", 8081),
    ("[::1]", 8081),
    ("fe80::1", 8081),
    ("10.0.0.1", 1),
    ("k", 8081),
    ("S", 8081),
    ("stra\u00dfe.example", 8081),
    ("\ufb01sh.example", 8081),
    ("\u03a3\u03af\u03c3\u03c5\u03c6\u03bf\u03c2.example", 8081),
]

METHODS = ["GET", "HEAD", "POST", "PUT", "DELETE", "PATCH", "OPTIONS"]

REQUEST_METHODS: list[str | None] = [
    None,
    "",
    "POST",
    "post",
    "GET",
    "put",
    "DELETE",
    "PATCH",
    "HEAD",
    "OPTIONS",
    "TRACE",
    "CONNECT",
    "et, he",
    "GET, POST",
    "ET",
    "T",
    " POST",
    "POST ",
    "PO",
    "POSTX",
    "\u00df",
    "options, ",
]

REQUEST_HEADERS: list[str | None] = [
    None,
    "",
    " ",
    ",",
    "X-B, content-type ,X-A",
    "a,,b",
    "A,a,B",
    "x-custom",
    "X-Custom,X-custom",
    "a, b, c, d, e",
    "content-type",
    "Content-Type,Authorization,X-API-Token",
    "\xa0a\xa0, \x85b",
    "\x1fz, y",
    "x-\u00fcn\u00ef",
    "b\u00e9, a, B",
]


def origins_for(host: str, port: int) -> list[str | None]:
    base: list[str | None] = [
        None,
        "",
        " ",
        "null",
        "*",
        "http://localhost",
        f"http://localhost:{port}",
        f"http://LOCALHOST:{port}",
        f"HTTP://localhost:{port}",
        f"http://localhost:{port}/",
        f"http://localhost:{port} ",
        f" http://localhost:{port}",
        f"http://localhost:{port}x",
        f"http://localhost:{port + 1}",
        f"https://localhost:{port}",
        f"http://127.0.0.1:{port}",
        f"http://127.0.0.1:{port}/path",
        f"http://127.0.0.2:{port}",
        f"http://[::1]:{port}",
        f"http://1:{port}",
        f"http://::{port}",
        f"http://{host}:{port}",
        f"http://{host.upper()}:{port}",
        f"http://{host.lower()}:{port}",
        f"http://{host.casefold()}:{port}",
        f"http://{host.swapcase()}:{port}",
        f"http://{host.title()}:{port}",
        f"http://{host}:{port}/",
        f"http://{host}:{port + 1}",
        "http://evil.example",
        "https://evil.example",
        "vscode-webview://abc",
        "vscode-webview://",
        "vscode-webview:/",
        "vscode-webview:",
        "VSCODE-WEBVIEW://abc",
        "Vscode-Webview://abc",
        "xvscode-webview://abc",
        " vscode-webview://abc",
        "vscode-webview://abc ",
        "vscode-webview://\u00e9",
        "http://caf\u00e9.example",
        f"http://{host}",
        f"http://\u017f.example:{port}",
        f"http://\u017f:{port}",
        f"http://\u212a:{port}",
        f"http://strasse.example:{port}",
        f"http://STRASSE.example:{port}",
        f"http://stra\u1e9ee.example:{port}",
        f"http://fish.example:{port}",
        f"http://\u03c3\u03af\u03c3\u03c5\u03c6\u03bf\u03c3.example:{port}",
    ]
    return base


def make_app(host: str, port: int) -> flask.Flask:
    app = flask.Flask("web_cors_recorder")
    origins: list[str | re.Pattern[str]] = [
        f"http://localhost:{port}",
        f"http://127.0.0.1:{port}",
        re.compile(r"^vscode-webview://"),
    ]
    if host not in ("127.0.0.1", "localhost", "::1"):
        origins.append(f"http://{host}:{port}")
    CORS(app, origins=origins, supports_credentials=False)

    @app.route("/x", methods=["GET", "POST", "PUT", "DELETE", "PATCH"])
    def view() -> str:
        return "ok"

    return app


def answer(
    client: Any,
    method: str,
    origin: str | None,
    request_method: str | None,
    request_headers: str | None,
    private_network: str | None,
) -> list[list[str]]:
    headers: dict[str, str] = {}
    if origin is not None:
        headers["Origin"] = origin
    if request_method is not None:
        headers["Access-Control-Request-Method"] = request_method
    if request_headers is not None:
        headers["Access-Control-Request-Headers"] = request_headers
    if private_network is not None:
        headers["Access-Control-Request-Private-Network"] = private_network
    response = client.open("/x", method=method, headers=headers)
    return sorted(
        [name.lower(), value]
        for name, value in response.headers
        if name.lower().startswith("access-control-") or name.lower() == "vary"
    )


def record_answers(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    for host, port in HOSTS:
        client = make_app(host, port).test_client()
        origins = origins_for(host, port)
        # A plain request and a preflight without extra headers, for every origin.
        for origin in origins:
            for method in ("GET", "OPTIONS"):
                cases.append(case(client, host, port, method, origin, None, None, None))
            cases.append(
                case(client, host, port, rng.choice(METHODS), origin, None, None, None)
            )
        # The private network header, with the own origin.
        own = f"http://localhost:{port}"
        for method in ("GET", "OPTIONS"):
            for private_network in ("true", "True", "false", ""):
                cases.append(
                    case(client, host, port, method, own, None, None, private_network)
                )
        # A preflight: the answer depends on the asked method, the asked headers and the origin.
        for origin in origins:
            for _ in range(3):
                cases.append(
                    case(
                        client,
                        host,
                        port,
                        "OPTIONS",
                        origin,
                        rng.choice(REQUEST_METHODS),
                        rng.choice(REQUEST_HEADERS),
                        rng.choice([None, None, "true", "false"]),
                    )
                )
        if host in ("127.0.0.1", "0.0.0.0", "[::1]"):
            for request_method in REQUEST_METHODS:
                for request_headers in REQUEST_HEADERS:
                    cases.append(
                        case(
                            client,
                            host,
                            port,
                            "OPTIONS",
                            own,
                            request_method,
                            request_headers,
                            None,
                        )
                    )
    return cases


def case(
    client: Any,
    host: str,
    port: int,
    method: str,
    origin: str | None,
    request_method: str | None,
    request_headers: str | None,
    private_network: str | None,
) -> dict[str, Any]:
    return {
        "host": host,
        "port": port,
        "method": method,
        "origin": origin,
        "request_method": request_method,
        "request_headers": request_headers,
        "private_network": private_network,
        "out": answer(
            client, method, origin, request_method, request_headers, private_network
        ),
    }


def main() -> None:
    rng = random.Random(20260604)
    write_vectors("web_cors", {"answers": record_answers(rng)})


if __name__ == "__main__":
    main()
