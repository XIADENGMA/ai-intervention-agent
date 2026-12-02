"""Record vectors for `web::origin`: the cross-origin write check.

Sets:

- `state`: `_may_change_state(method, path)`.
- `origin_parts`: `_origin_parts(value)`.
- `cross_origin`: `is_cross_origin_write(...)` for headers, a `Host` and an allow-list.
- `allow_list`: the origins that a real `WebFeedbackUI` allows writes from, for a bind host, a
  port, the constructor's `external_base_url` and the one in the settings.
"""

from __future__ import annotations

import random
import re
import sys
from pathlib import Path
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import web_ui_security  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_security import (  # noqa: E402
    _may_change_state,
    _origin_parts,
    is_cross_origin_write,
)

METHODS = [
    "GET",
    "HEAD",
    "OPTIONS",
    "POST",
    "PUT",
    "PATCH",
    "DELETE",
    "post",
    "Options",
    "TRACE",
    "CONNECT",
    "",
]
PATHS = [
    "/",
    "/api/feedback",
    "/api/feedback/",
    "/api/submit",
    "/api/tasks",
    "/api/session",
    "",
    "/API/feedback",
]

ORIGINS = [
    None,
    "",
    " ",
    "null",
    "NULL",
    "http://127.0.0.1:8081",
    "http://127.0.0.1:8081/",
    "http://127.0.0.1:8082",
    "http://localhost:8081",
    "http://LOCALHOST:8081",
    "http://localhost",
    "http://localhost:80",
    "https://localhost:443",
    "https://localhost",
    "http://[::1]:8081",
    "http://[::1]",
    "http://192.168.1.5:8081",
    "http://192.168.1.6:8081",
    "http://0.0.0.0:8081",
    "https://ai.example.com",
    "https://AI.example.com:443",
    "https://ai.example.com:8443",
    "http://ai.example.com",
    "http://evil.example",
    "vscode-webview://abc123",
    "vscode-webview://",
    "VSCODE-WEBVIEW://x",
    " vscode-webview://x",
    "file://",
    "chrome-extension://abc",
    "ftp://127.0.0.1:8081",
    "http://",
    "http://:8081",
    "http://127.0.0.1:99999",
    "http://127.0.0.1:x",
    "http://[::1",
    "127.0.0.1:8081",
    "//127.0.0.1:8081",
    "http://user@127.0.0.1:8081",
    "http://127.0.0.1:8081\t",
    "\thttp://127.0.0.1:8081",
    "http://ai.example.com.",
    "http://[fe80::1%25eth0]:8081",
]

FETCH_SITES = [
    None,
    "",
    "same-origin",
    "SAME-ORIGIN",
    " none ",
    "none",
    "same-site",
    "cross-site",
    "weird",
    "  ",
]

HOSTS = [
    "127.0.0.1:8081",
    "127.0.0.1",
    "localhost:8081",
    "[::1]:8081",
    "192.168.1.5:8081",
    "ai.example.com",
    "ai.example.com:8443",
    "evil.example",
    "",
    "x y",
    "[::1",
    "HOST.EXAMPLE:80",
    "127.0.0.1:99999",
]

EXTERNALS = [
    "",
    "https://ai.example.com",
    "https://ai.example.com:8443/",
    "nope",
    "ftp://x",
    "http://[::1]:9",
    "HTTPS://UPPER.example.com",
    " https://padded.example.com ",
]
BIND_HOSTS = [
    "127.0.0.1",
    "localhost",
    "::1",
    "0.0.0.0",
    "192.168.1.5",
    "::",
    "example.com",
]


class FakeConfig:
    """What `get_config()` answers in `web_ui_security`: a `web_ui` section with one URL."""

    def __init__(self, external_base_url: str) -> None:
        self.external_base_url = external_base_url

    def get_section(self, name: str) -> dict[str, str]:
        return {"external_base_url": self.external_base_url}


_UIS: dict[tuple[str, int, str], Any] = {}


def allowed_for(
    host: str, port: int, externals: list[str]
) -> list[str | re.Pattern[str]]:
    """The allow-list of a real `WebFeedbackUI`: the constructor argument and the setting."""
    constructor_url = externals[0] if externals else ""
    setting_url = externals[1] if len(externals) > 1 else ""
    key = (host, port, constructor_url)
    if key not in _UIS:
        _UIS[key] = WebFeedbackUI(
            prompt="",
            predefined_options=[],
            host=host,
            port=port,
            external_base_url=constructor_url,
        )
    web_ui_security.get_config = cast("Any", lambda: FakeConfig(setting_url))
    return _UIS[key]._allowed_write_origins()


def encode_allowed(allowed: list[str | re.Pattern[str]]) -> list[Any]:
    return [{"re": a.pattern} if isinstance(a, re.Pattern) else a for a in allowed]


def main() -> None:
    rng = random.Random(20260603)
    state = [
        {"method": m, "path": p, "out": _may_change_state(m, p)}
        for m in METHODS
        for p in PATHS
    ]
    texts = [o for o in ORIGINS if o is not None] + tricky_strings(71, 80, 14)
    origin_parts = []
    for text in texts:
        parts = _origin_parts(text)
        origin_parts.append({"in": text, "out": list(parts) if parts else None})

    cross = []
    for _ in range(4000):
        host = rng.choice(BIND_HOSTS)
        port = rng.choice([8081, 80, 443, 9])
        externals = [rng.choice(EXTERNALS) for _ in range(rng.choice([0, 1, 2]))]
        allowed = allowed_for(host, port, externals)
        method = rng.choice(["POST", "POST", "PUT", "DELETE", "GET", "OPTIONS"])
        path = rng.choice(PATHS)
        origin = rng.choice(ORIGINS)
        fetch_site = rng.choice(FETCH_SITES)
        request_host = rng.choice(HOSTS)
        cross.append(
            {
                "bind": host,
                "port": port,
                "externals": externals,
                "method": method,
                "path": path,
                "origin": origin,
                "fetch_site": fetch_site,
                "host": request_host,
                "out": is_cross_origin_write(
                    method=method,
                    origin=origin,
                    fetch_site=fetch_site,
                    host=request_host,
                    allowed_origins=allowed,
                    path=path,
                ),
            }
        )
    # Every origin against the plain loopback list, with its own Host.
    for origin in ORIGINS:
        for request_host in HOSTS:
            allowed = allowed_for("127.0.0.1", 8081, [])
            cross.append(
                {
                    "bind": "127.0.0.1",
                    "port": 8081,
                    "externals": [],
                    "method": "POST",
                    "path": "/api/submit",
                    "origin": origin,
                    "fetch_site": None,
                    "host": request_host,
                    "out": is_cross_origin_write(
                        method="POST",
                        origin=origin,
                        fetch_site=None,
                        host=request_host,
                        allowed_origins=allowed,
                        path="/api/submit",
                    ),
                }
            )

    allow_list = []
    for host in BIND_HOSTS:
        for port in (8081, 80):
            for externals in (
                [],
                ["https://ai.example.com"],
                ["nope", "http://[::1]:9"],
                ["", " https://padded.example.com "],
            ):
                allowed = allowed_for(host, port, externals)
                allow_list.append(
                    {
                        "bind": host,
                        "port": port,
                        "externals": externals,
                        "out": encode_allowed(allowed),
                    }
                )
    write_vectors(
        "web_origin",
        {
            "state": state,
            "origin_parts": origin_parts,
            "cross_origin": cross,
            "allow_list": allow_list,
        },
    )


if __name__ == "__main__":
    main()
