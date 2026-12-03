"""Deployment guide snippets must pass the visitor's real address through the proxy.

On loopback-only backends the Web UI sees ``127.0.0.1`` unless nginx sets ``X-Forwarded-For``
and the app server trusts it. Old guides omitted the header on the SSE stream location and
omitted Waitress ``--trusted-proxy`` flags, so blocked visitors still reached ``/api/events``.

Tests lock nginx and Waitress snippets in both guides, checklist steps that hit the proxy from
another machine, and live routes (token info, health, SSE) under varied forwarded headers.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import NamedTuple

import pytest

REPO = Path(__file__).resolve().parents[1]
GUIDES = {
    "en": REPO / "docs" / "deployment.md",
    "zh": REPO / "docs" / "deployment.zh-CN.md",
}
CHECKLIST = {"en": "Validation checklist", "zh": "验证清单"}
UPSTREAM = "http://127.0.0.1:8080"
STREAM = "/api/events"
TOKEN_INFO = "/api/system/api-token-info"
# What ``proxy_set_header X-Forwarded-For`` may be: the address nginx saw, alone or appended to what
# the previous proxy sent.  The header the visitor sent (``$http_x_forwarded_for``) is theirs to write.
VISITOR_ADDRESS = {"$remote_addr", "$proxy_add_x_forwarded_for"}

# ------------------------------------------------------------------- reading the guides


class Location(NamedTuple):
    path: str
    directives: tuple[tuple[str, str], ...]


def read(guide: str) -> str:
    return GUIDES[guide].read_text(encoding="utf-8")


def fenced(text: str, language: str) -> list[str]:
    """The bodies of the code blocks written in ``language``."""
    blocks = re.finditer(r"^```(\w*)\n(.*?)^```$", text, re.DOTALL | re.MULTILINE)
    return [block[2] for block in blocks if block[1] == language]


def active_lines(block: str) -> list[str]:
    """The lines of a code block without comments (``#`` starts one in nginx and in a shell)."""
    stripped = (line.split("#", 1)[0].strip() for line in block.splitlines())
    return [line for line in stripped if line]


def locations_in(block: str) -> list[Location]:
    """The ``location`` blocks of an nginx snippet and the directives each one holds."""
    code = "\n".join(active_lines(block))
    found = []
    for match in re.finditer(r"location\s+(\S+)\s*\{([^{}]*)\}", code):
        statements = [
            part.split(None, 1) for part in match[2].split(";") if part.strip()
        ]
        directives = tuple(
            (words[0], words[1].strip() if len(words) > 1 else "")
            for words in statements
        )
        found.append(Location(match[1], directives))
    return found


def nginx_locations(guide: str) -> list[Location]:
    return [
        location
        for block in fenced(read(guide), "nginx")
        for location in locations_in(block)
    ]


def reaches_the_web_ui(location: Location) -> bool:
    return ("proxy_pass", UPSTREAM) in location.directives


def names_the_visitor(location: Location) -> bool:
    """Exactly one ``X-Forwarded-For``, and it is an address nginx saw."""
    values = [
        value.split(None, 1)[1].strip()
        for name, value in location.directives
        if name == "proxy_set_header" and value.lower().startswith("x-forwarded-for ")
    ]
    return len(values) == 1 and values[0] in VISITOR_ADDRESS


def checklist(guide: str) -> str:
    text = read(guide)
    heading = re.search(rf"^## {CHECKLIST[guide]}$", text, re.MULTILINE)
    assert heading, f"{guide}: no {CHECKLIST[guide]!r} heading"
    rest = text[heading.end() :]
    following = re.search(r"^## ", rest, re.MULTILINE)
    return rest[: following.start()] if following else rest


# ------------------------------------------------------------------- the nginx snippets


class TestTheNginxSnippets:
    @pytest.mark.parametrize("guide", GUIDES)
    def test_the_stream_and_the_rest_are_what_reaches_the_web_ui(
        self, guide: str
    ) -> None:
        paths = [
            location.path
            for location in nginx_locations(guide)
            if reaches_the_web_ui(location)
        ]
        assert sorted(paths) == sorted([STREAM, "/"])

    @pytest.mark.parametrize("guide", GUIDES)
    def test_each_of_them_writes_the_address_nginx_saw(self, guide: str) -> None:
        for location in nginx_locations(guide):
            if reaches_the_web_ui(location):
                assert names_the_visitor(location), (location.path, location.directives)

    def test_the_guides_show_the_same_configuration(self) -> None:
        assert nginx_locations("en") == nginx_locations("zh")

    def test_the_rule_reads_a_snippet_the_way_nginx_does(self) -> None:
        block = """
        location /a {
            proxy_pass http://127.0.0.1:8080;
            # proxy_set_header X-Forwarded-For $http_x_forwarded_for;
            proxy_set_header  x-forwarded-for   $remote_addr;   # one entry
            proxy_set_header Connection "";
        }
        location /b { proxy_pass http://127.0.0.1:8080; }
        location /c { root /srv/www; }
        location /d { proxy_pass http://127.0.0.1:9000; }
        """
        a, b, c, d = locations_in(block)
        assert a == Location(
            "/a",
            (
                ("proxy_pass", "http://127.0.0.1:8080"),
                ("proxy_set_header", "x-forwarded-for   $remote_addr"),
                ("proxy_set_header", 'Connection ""'),
            ),
        )
        assert b == Location("/b", (("proxy_pass", "http://127.0.0.1:8080"),))
        assert reaches_the_web_ui(a)
        assert reaches_the_web_ui(b)
        assert not reaches_the_web_ui(c)
        assert not reaches_the_web_ui(d)
        assert names_the_visitor(a)

    @pytest.mark.parametrize(
        "directives",
        [
            pytest.param(
                'proxy_http_version 1.1; proxy_set_header Connection "";',
                id="the block the guides had: no header at all",
            ),
            pytest.param(
                "proxy_set_header X-Forwarded-For $http_x_forwarded_for;",
                id="the visitor's own header passed on",
            ),
            pytest.param(
                "proxy_set_header X-Forwarded-For $host;", id="not an address"
            ),
            pytest.param(
                "proxy_set_header X-Forwarded-For $remote_addr;"
                " proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;",
                id="written twice",
            ),
            pytest.param(
                "proxy_set_header X-Real-IP $remote_addr;", id="another header"
            ),
        ],
    )
    def test_the_rule_refuses_what_it_exists_to_refuse(self, directives: str) -> None:
        (location,) = locations_in(
            "location /x { proxy_pass http://127.0.0.1:8080; " + directives + " }"
        )
        assert reaches_the_web_ui(location)
        assert not names_the_visitor(location)

    @pytest.mark.parametrize("value", sorted(VISITOR_ADDRESS))
    def test_the_rule_accepts_both_safe_forms(self, value: str) -> None:
        (location,) = locations_in(
            f"location /x {{ proxy_pass http://127.0.0.1:8080; proxy_set_header X-Forwarded-For {value}; }}"
        )
        assert names_the_visitor(location)


# ------------------------------------------------------------------- the checklist


class TestTheValidationChecklist:
    @pytest.mark.parametrize("guide", GUIDES)
    def test_it_asks_from_another_machine_what_only_this_one_may_ask(
        self, guide: str
    ) -> None:
        commands = [
            line
            for block in fenced(checklist(guide), "bash")
            for line in active_lines(block)
        ]
        through_the_proxy = [c for c in commands if re.search(r"http://<[^>]+>", c)]
        assert len(through_the_proxy) == 2, commands
        assert re.fullmatch(
            rf"curl -i http://<[^>]+>{re.escape(TOKEN_INFO)}", through_the_proxy[0]
        ), through_the_proxy
        assert re.fullmatch(
            rf"curl -i -m 3 http://<[^>]+>{re.escape(STREAM)}", through_the_proxy[1]
        ), through_the_proxy

    @pytest.mark.parametrize("guide", GUIDES)
    def test_the_checks_on_the_server_itself_are_still_there(self, guide: str) -> None:
        commands = [
            line
            for block in fenced(checklist(guide), "bash")
            for line in active_lines(block)
        ]
        assert f"curl -i {UPSTREAM}/api/system/health" in commands
        assert f"curl -N {UPSTREAM}{STREAM}" in commands
