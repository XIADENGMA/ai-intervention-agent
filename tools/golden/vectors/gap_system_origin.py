"""Record vectors for the policy of `tests/test_cross_origin_writes_r787.py`.

That test file calls `is_cross_origin_write` with fixed allow-lists and a fixed `Host`, and the
`web_origin` vector samples the rule from a random grid. This recorder holds the exact calls of
the test file (`literal`) and the full product of every value that the file uses (`grid`), so that
no case of the file depends on the sampling of `web_origin`.

Sets:

- `literal`: the calls of `TestThePolicy` and `TestTheOneGetThatClearsState`, in the order of the
  file, with the allow-list of the file (`test`) or an empty one (`none`).
- `grid`: every method, path, `Origin`, `Sec-Fetch-Site`, `Host` and allow-list that the file
  uses, as `[method, path, origin, fetch_site, host, allow_list, refused]`.
- `allow_list`: the origins that a real `WebFeedbackUI` allows writes from, for the ports and the
  `external_base_url` values that the file builds.
"""

from __future__ import annotations

import itertools
import re
import sys
from pathlib import Path
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import web_ui_security  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_security import is_cross_origin_write  # noqa: E402

# The allow-list of the test file. The pattern is the one of the CORS list.
TEST_ALLOWED: list[Any] = [
    "http://localhost:8080",
    "http://127.0.0.1:8080",
    re.compile(r"^vscode-webview://"),
]
LISTS: dict[str, list[Any]] = {"test": TEST_ALLOWED, "none": []}
HOST = "127.0.0.1:8080"

SAFE_METHODS = ["GET", "HEAD", "OPTIONS", "get"]
WRITE_METHODS = ["POST", "PUT", "PATCH", "DELETE", "post"]

SAME_ORIGIN_SITES = ["same-origin", "none", "SAME-ORIGIN", " same-origin "]
CROSS_SITES = ["cross-site", "same-site", "something-new"]
SAME_AUTHORITY = [
    ("http://example.com", "example.com"),
    ("http://example.com:80", "example.com"),
    ("http://example.com", "example.com:80"),
    ("https://example.com:443", "example.com"),
    ("http://EXAMPLE.com:8080", "example.COM:8080"),
    ("http://[::1]:8080", "[::1]:8080"),
    ("http://[::1]", "[::1]"),
    ("https://agent.example.com", "agent.example.com"),
]
OTHER_AUTHORITY = [
    ("http://example.com:8081", "example.com:8080"),
    ("http://example.com", "example.com:8080"),
    ("http://localhost:8080", "127.0.0.1:8080"),
    ("http://127.0.0.1:3000", "127.0.0.1:8080"),
    ("http://evil.example", "127.0.0.1:8080"),
    ("http://127.0.0.1:8080.evil.example", "127.0.0.1:8080"),
    ("http://[::1]:8081", "[::1]:8080"),
]
NOT_HTTP_ORIGINS = [
    "null",
    "NULL",
    "file://",
    "chrome-extension://abcdefgh",
    "about:blank",
    "javascript:alert(1)",
    "ftp://127.0.0.1:8080",
    "//evil.example",
    "evil.example",
    "http://",
    "http://[::1",
    "http://host:99999",
    "http://host:notaport",
    "\x00",
]
FEEDBACK = "/api/feedback"
OTHER_GET_PATHS = ["/api/health", "/api/tasks", "/api/config", "/"]


def call(
    method: str,
    origin: str | None,
    fetch_site: str | None,
    *,
    host: str = HOST,
    allow: str = "test",
    path: str = "",
) -> dict[str, Any]:
    """One call as the test file makes it, with the answer of the baseline."""
    return {
        "method": method,
        "origin": origin,
        "fetch_site": fetch_site,
        "host": host,
        "allow": allow,
        "path": path,
        "refused": is_cross_origin_write(
            method=method,
            origin=origin,
            fetch_site=fetch_site,
            host=host,
            allowed_origins=LISTS[allow],
            path=path,
        ),
    }


def literal_calls() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    add = out.append

    # test_safe_methods_are_never_refused
    for method in SAFE_METHODS:
        add(call(method, "https://evil.example", "cross-site"))
        add(call(method, "null", None))
    # test_a_foreign_page_is_refused_on_every_write_method
    for method in WRITE_METHODS:
        add(call(method, "https://evil.example", "cross-site"))
    # test_a_client_that_is_not_a_browser_sends_neither_header
    add(call("POST", None, None))
    add(call("POST", "", ""))
    # test_the_browsers_own_same_origin_statement_is_enough
    for site in SAME_ORIGIN_SITES:
        add(call("POST", "https://agent.example.com", site))
        add(call("POST", None, site))
    # test_a_browser_calling_it_cross_site_without_an_origin_is_refused
    for site in CROSS_SITES:
        add(call("POST", None, site))
        add(call("POST", "", site))
    # test_the_page_may_be_the_servers_own
    for site in [None, "cross-site", "same-site"]:
        add(call("POST", "http://192.168.1.5:8080", site))
        add(call("POST", "http://192.168.1.5:8080", site, host="192.168.1.5:8080"))
    # test_same_authority_spelled_differently_is_still_the_servers_own
    for origin, host in SAME_AUTHORITY:
        add(call("POST", origin, None, host=host, allow="none"))
    # test_a_different_host_or_port_is_a_different_origin
    for origin, host in OTHER_AUTHORITY:
        add(call("POST", origin, None, host=host, allow="none"))
    # test_the_allow_list_is_exact_for_strings_and_a_prefix_match_for_patterns
    for origin in [
        "http://localhost:8080",
        "http://127.0.0.1:8080",
        "vscode-webview://abc-123",
        "http://localhost:8081",
        "http://127.0.0.1:8081",
        "evil-vscode-webview://abc",
        "https://vscode-webview://abc",
    ]:
        add(call("POST", origin, "cross-site"))
    # test_nothing_that_is_not_an_http_origin_is_accepted_and_nothing_raises
    for origin in NOT_HTTP_ORIGINS:
        add(call("POST", origin, "cross-site", allow="none"))
        add(call("POST", origin, None, allow="none"))
    # test_an_empty_allow_list_still_lets_the_servers_own_origin_through
    add(call("POST", "http://127.0.0.1:8080", None, allow="none"))

    # TestTheOneGetThatClearsState
    for method in ["GET", "HEAD", "get"]:
        add(call(method, "https://evil.example", "cross-site", path=FEEDBACK))
        add(call(method, None, "cross-site", path=FEEDBACK))
        add(call(method, None, "same-site", path=FEEDBACK))
    for method in ["GET", "HEAD"]:
        add(call(method, None, "none", path=FEEDBACK))
        add(call(method, None, "same-origin", path=FEEDBACK))
        add(call(method, None, None, path=FEEDBACK))
        add(call(method, "http://127.0.0.1:8080", "cross-site", path=FEEDBACK))
    add(call("OPTIONS", "https://evil.example", "cross-site", path=FEEDBACK))
    for path in OTHER_GET_PATHS:
        add(call("GET", "https://evil.example", "cross-site", path=path))
    return out


def grid_values() -> dict[str, list[Any]]:
    """Every value that the test file uses for one argument."""
    origins: list[str | None] = [None, "", "https://evil.example"]
    origins += [o for o, _ in SAME_AUTHORITY + OTHER_AUTHORITY]
    origins += NOT_HTTP_ORIGINS
    origins += [
        "http://localhost:8080",
        "http://127.0.0.1:8080",
        "http://127.0.0.1:8081",
        "http://localhost:8081",
        "http://localhost:3000",
        "http://localhost",
        "http://192.168.1.5:8080",
        "vscode-webview://abc-123",
        "vscode-webview://0123abcd",
        "evil-vscode-webview://abc",
        "https://vscode-webview://abc",
    ]
    hosts = [HOST, "192.168.1.5:8080", "example.com", "[::1]:8080"]
    hosts += [h for _, h in SAME_AUTHORITY + OTHER_AUTHORITY]
    return {
        # The method only decides whether the path may change state, and the `state` set of
        # `web_origin` holds that table. Three pairs show a write, the one read that counts as a
        # write, and a read that does not.
        "method_paths": [["POST", ""], ["GET", FEEDBACK], ["HEAD", "/api/health"]],
        "origins": list(dict.fromkeys(origins)),
        "sites": [None, "", *SAME_ORIGIN_SITES, *CROSS_SITES],
        "hosts": list(dict.fromkeys(hosts)),
    }


def grid(values: dict[str, list[Any]]) -> list[list[Any]]:
    rows: list[list[Any]] = []
    for (method, path), origin, site, host, allow in itertools.product(
        values["method_paths"],
        values["origins"],
        values["sites"],
        values["hosts"],
        LISTS,
    ):
        refused = is_cross_origin_write(
            method=method,
            origin=origin,
            fetch_site=site,
            host=host,
            allowed_origins=LISTS[allow],
            path=path,
        )
        rows.append([method, path, origin, site, host, allow, refused])
    return rows


class FakeConfig:
    """What `get_config()` answers in `web_ui_security`: a `web_ui` section with one URL."""

    def __init__(self, external_base_url: str) -> None:
        self.external_base_url = external_base_url

    def get_section(self, name: str) -> dict[str, str]:
        assert name == "web_ui"
        return {"external_base_url": self.external_base_url}


def allow_list_cases() -> list[dict[str, Any]]:
    """`(port, constructor URL, setting URL)` as the file builds its Web UIs."""
    builds = [
        (18787, "", ""),
        (18789, "", ""),
        (18790, "", ""),
        (18790, "http://agent.home:8080", ""),
        (18791, "", "https://agent.example.com"),
        (18792, "", ""),
        (18793, "", ""),
        (18794, "", ""),
        (18787, "https://agent.example.com", "https://agent.example.com"),
        (18787, "http://agent.home:8080", "https://agent.example.com"),
    ]
    out = []
    original = web_ui_security.get_config
    try:
        for port, constructor_url, setting_url in builds:
            ui = WebFeedbackUI(
                prompt="",
                predefined_options=[],
                host="127.0.0.1",
                port=port,
                external_base_url=constructor_url,
            )
            web_ui_security.get_config = cast(
                "Any", lambda u=setting_url: FakeConfig(u)
            )
            allowed = ui._allowed_write_origins()
            out.append(
                {
                    "bind": "127.0.0.1",
                    "port": port,
                    "externals": [constructor_url, setting_url],
                    "out": [
                        {"re": a.pattern} if isinstance(a, re.Pattern) else a
                        for a in allowed
                    ],
                }
            )
    finally:
        web_ui_security.get_config = original
    return out


def main() -> None:
    literal = literal_calls()
    rows = grid(grid_values())
    allow_list = allow_list_cases()
    write_vectors(
        "gap_system_origin",
        {
            "lists": {
                name: [a.pattern if isinstance(a, re.Pattern) else a for a in items]
                for name, items in LISTS.items()
            },
            "literal": literal,
            "grid": rows,
            "allow_list": allow_list,
        },
    )
    refused = sum(1 for row in rows if row[-1])
    print(
        f"{len(literal)} literal calls, {len(rows)} grid cases ({refused} refused), "
        f"{len(allow_list)} allow-lists"
    )


if __name__ == "__main__":
    main()
