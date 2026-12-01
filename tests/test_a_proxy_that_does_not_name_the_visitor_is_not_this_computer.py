"""A local reverse proxy that does not say who the visitor is does not make the visitor this computer.

``trusted_proxy_hops`` (1 or more) tells the Web UI to read the visitor from ``X-Forwarded-For``. A
proxy on this computer connects from ``127.0.0.1`` whoever the visitor is. When such a request carries
other headers of a proxy (``X-Forwarded-Proto``, ``Forwarded``, ``X-Real-IP``) but no usable
``X-Forwarded-For``, the visitor is unknown and the connection address is only the proxy's. That
address used to count as this computer: the token wall let the visitor in, and the routes that start
programs or change settings answered. Neither does now.

Pinned here:

* what hides the visitor, and what does not: a request with no proxy header (a program or a browser on
  this computer), a proxy that does name the visitor, ``trusted_proxy_hops = 0`` (the owner counts the
  proxy's traffic as this computer), and a connection that is not from loopback;
* the token wall asks a hidden visitor for the token, for a request, a page and a stream;
* the routes of ``system.py`` need a loopback address or the token for a hidden visitor, also on a Web
  UI that listens on loopback only;
* the same on real sockets;
* the log line that names the fix.
"""

from __future__ import annotations

import http.client
import json
import threading
from collections.abc import Generator, Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest
from flask import g
from werkzeug.serving import BaseWSGIServer, make_server

from ai_intervention_agent import web_ui_security
from ai_intervention_agent import web_ui_validators as validators
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_auth import TOKEN_HEADER
from ai_intervention_agent.web_ui_routes import system as system_module
from tests.test_web_ui_token_wall import TOKEN, Wall, with_token

REPO_ROOT = Path(__file__).resolve().parents[1]
ALLOWED = ["127.0.0.0/8", "::1/128", "192.168.0.0/16"]
# A visitor that the access control lets in, so that the wall is what answers.
VISITOR = "192.168.10.77"

# Headers of a proxy that does not send ``X-Forwarded-For``.
PROTO = {"X-Forwarded-Proto": "https"}
HOST = {"X-Forwarded-Host": "ai.example.com"}
RFC_7239 = {"Forwarded": f"for={VISITOR};proto=https"}
REAL_IP = {"X-Real-IP": VISITOR}
NO_ADDRESS = [PROTO, HOST, RFC_7239, REAL_IP]
NO_ADDRESS_IDS = ["proto", "host", "forwarded", "real-ip"]
NAMED = {"X-Forwarded-For": VISITOR}

# id, the address of the connection, the headers, trusted_proxy_hops (None: the default), hidden
CASES: list[tuple[str, str, dict[str, str], int | None, bool]] = [
    ("a-program-on-this-computer", "127.0.0.1", {}, None, False),
    ("a-program-on-ipv6-loopback", "::1", {}, None, False),
    ("a-proxy-that-names-the-visitor", "127.0.0.1", NAMED, None, False),
    (
        "a-proxy-that-names-this-computer",
        "127.0.0.1",
        {"X-Forwarded-For": "127.0.0.1"},
        None,
        False,
    ),
    (
        "a-proxy-that-names-the-visitor-and-more",
        "127.0.0.1",
        {**PROTO, **NAMED},
        None,
        False,
    ),
    ("two-hops-and-one-entry", "127.0.0.1", NAMED, 2, False),
    ("only-the-proto", "127.0.0.1", PROTO, None, True),
    ("only-the-host", "127.0.0.1", HOST, None, True),
    ("only-rfc-7239", "127.0.0.1", RFC_7239, None, True),
    ("only-the-real-ip", "127.0.0.1", REAL_IP, None, True),
    ("a-name-in-lower-case", "127.0.0.1", {"x-real-ip": VISITOR}, None, True),
    ("an-empty-list", "127.0.0.1", {**PROTO, "X-Forwarded-For": ","}, None, True),
    ("ipv6-loopback", "::1", REAL_IP, None, True),
    ("mapped-loopback", "::ffff:127.0.0.1", REAL_IP, None, True),
    ("two-hops-and-no-address", "127.0.0.1", PROTO, 2, True),
    ("zero-hops-and-the-proto", "127.0.0.1", PROTO, 0, False),
    ("zero-hops-and-the-real-ip", "127.0.0.1", REAL_IP, 0, False),
    ("zero-hops-and-a-list", "127.0.0.1", NAMED, 0, False),
    ("another-device-with-a-proxy-header", "192.168.10.6", REAL_IP, None, False),
    ("another-device", "192.168.10.6", {}, None, False),
    ("a-stranger", VISITOR, REAL_IP, None, False),
]

GATES: list[tuple[str, str, dict[str, Any] | None]] = [
    ("GET", "/api/system/api-token-info", None),
    ("POST", "/api/system/rotate-api-token", None),
    ("POST", "/api/system/log-level", {}),
    ("POST", "/api/system/open-config-file", {"path": 1}),
    ("GET", "/api/system/open-config-file/info", None),
]


def configure(ui: WebFeedbackUI, hops: int | None) -> None:
    section: dict[str, Any] = {"allowed_networks": ALLOWED}
    if hops is not None:
        section["trusted_proxy_hops"] = hops
    ui.network_security_config = validators.validate_network_security_config(section)


def wall_with(
    monkeypatch: pytest.MonkeyPatch, *, host: str = "0.0.0.0", hops: int | None = None
) -> Wall:
    wall = Wall(monkeypatch, host=host)
    configure(wall.ui, hops)
    return wall


@contextmanager
def routes_that_know_a_token() -> Generator[None]:
    """The routes read the configuration; this gives them a token, and nothing is written."""
    config_class = type(system_module.get_config())
    with (
        patch.object(
            config_class,
            "get_network_security_config",
            return_value={"api_token": "", "api_token_rotated_at": ""},
        ),
        patch.object(system_module, "_get_configured_api_token", return_value=TOKEN),
    ):
        yield


@pytest.fixture
def wall(monkeypatch: pytest.MonkeyPatch) -> Wall:
    return wall_with(monkeypatch)


class TestWhatHidesTheVisitor:
    @pytest.mark.parametrize(
        ("peer", "headers", "hops", "hidden"),
        [case[1:] for case in CASES],
        ids=[case[0] for case in CASES],
    )
    def test_the_judgement(
        self,
        wall: Wall,
        peer: str,
        headers: dict[str, str],
        hops: int | None,
        hidden: bool,
    ) -> None:
        configure(wall.ui, hops)
        with wall.ui.app.test_request_context(
            "/", headers=headers, environ_overrides={"REMOTE_ADDR": peer}
        ):
            assert wall.ui._proxy_hides_the_visitor() is hidden

    def test_the_hook_keeps_the_answer_for_the_routes(self, wall: Wall) -> None:
        """What a route reads is what the hook decided, so a route cannot decide it again."""
        seen: list[bool] = []

        @wall.ui.app.route("/__probe")
        def probe() -> str:
            seen.append(bool(g.visitor_is_hidden))
            return "ok"

        for headers in ({**REAL_IP, **with_token()}, {}):
            wall.call("/__probe", address="127.0.0.1", headers=headers)

        assert seen == [True, False]


class TestTheTokenWall:
    @pytest.mark.parametrize("headers", NO_ADDRESS, ids=NO_ADDRESS_IDS)
    def test_a_visitor_that_the_proxy_does_not_name_needs_the_token(
        self, wall: Wall, headers: dict[str, str]
    ) -> None:
        response = wall.call("/api/tasks", address="127.0.0.1", headers=headers)

        assert response.status_code == 401
        assert response.get_json()["error"] == "token_required"

    @pytest.mark.parametrize("headers", NO_ADDRESS, ids=NO_ADDRESS_IDS)
    def test_the_token_lets_that_visitor_in(
        self, wall: Wall, headers: dict[str, str]
    ) -> None:
        response = wall.call(
            "/api/tasks", address="127.0.0.1", headers={**headers, **with_token()}
        )

        assert response.status_code == 200

    def test_a_wrong_token_is_refused(self, wall: Wall) -> None:
        response = wall.call(
            "/api/tasks",
            address="127.0.0.1",
            headers={**REAL_IP, **with_token("x" * 24)},
        )

        assert response.status_code == 401
        assert response.get_json()["error"] == "invalid_token"

    def test_the_page_is_the_sign_in_page(self, wall: Wall) -> None:
        response = wall.call("/", address="127.0.0.1", headers=PROTO)

        assert response.status_code == 401
        assert b'id="sign-in-form"' in response.data

    def test_a_stream_is_not_opened(self, wall: Wall) -> None:
        response = wall.call("/api/events", address="127.0.0.1", headers=REAL_IP)

        assert response.status_code == 401

    def test_a_visitor_who_signs_in_is_let_in_with_the_cookie(self, wall: Wall) -> None:
        client = wall.client()

        signed_in = wall.sign_in(client=client, address="127.0.0.1", headers=PROTO)
        after = wall.call(
            "/api/tasks", client=client, address="127.0.0.1", headers=PROTO
        )

        assert signed_in.status_code == 200
        assert after.status_code == 200

    def test_a_program_on_this_computer_is_let_in(self, wall: Wall) -> None:
        for address in ("127.0.0.1", "::1", "::ffff:127.0.0.1"):
            assert wall.call("/api/tasks", address=address).status_code == 200, address

    @pytest.mark.parametrize("forwarded_for", ["127.0.0.1", "::1", "::ffff:127.0.0.1"])
    def test_a_proxy_that_names_a_visitor_on_this_computer_lets_it_in(
        self, wall: Wall, forwarded_for: str
    ) -> None:
        response = wall.call(
            "/api/tasks",
            address="127.0.0.1",
            headers={**PROTO, "X-Forwarded-For": forwarded_for},
        )

        assert response.status_code == 200

    def test_a_proxy_that_names_another_visitor_is_asked_as_before(
        self, wall: Wall
    ) -> None:
        response = wall.call("/api/tasks", address="127.0.0.1", forwarded_for=VISITOR)

        assert response.status_code == 401

    @pytest.mark.parametrize("headers", NO_ADDRESS, ids=NO_ADDRESS_IDS)
    def test_zero_hops_keeps_the_traffic_of_a_local_proxy_local(
        self, monkeypatch: pytest.MonkeyPatch, headers: dict[str, str]
    ) -> None:
        wall = wall_with(monkeypatch, hops=0)

        response = wall.call("/api/tasks", address="127.0.0.1", headers=headers)

        assert response.status_code == 200

    def test_a_web_ui_on_loopback_has_no_wall_to_ask(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = wall_with(monkeypatch, host="127.0.0.1")

        response = wall.call("/api/tasks", address="127.0.0.1", headers=REAL_IP)

        assert response.status_code == 200

    def test_wrong_tokens_through_the_proxy_never_lock_a_local_program_out(
        self, wall: Wall
    ) -> None:
        refused = [
            wall.call(
                "/api/tasks",
                address="127.0.0.1",
                headers={**REAL_IP, **with_token("x" * 24)},
            ).status_code
            for _ in range(15)
        ]

        assert 429 in refused
        assert wall.call("/api/tasks", address="127.0.0.1").status_code == 200

    def test_the_address_of_a_network_card_with_a_proxy_header_is_asked_as_before(
        self, wall: Wall
    ) -> None:
        response = wall.call("/api/tasks", address="192.168.10.6", headers=REAL_IP)

        assert response.status_code == 401


class TestTheRoutesThatChangeSettings:
    @pytest.mark.parametrize("headers", NO_ADDRESS, ids=NO_ADDRESS_IDS)
    @pytest.mark.parametrize(("method", "path", "body"), GATES)
    def test_a_hidden_visitor_is_refused_on_a_web_ui_that_listens_on_loopback(
        self,
        monkeypatch: pytest.MonkeyPatch,
        headers: dict[str, str],
        method: str,
        path: str,
        body: dict[str, Any] | None,
    ) -> None:
        wall = wall_with(monkeypatch, host="127.0.0.1")
        config_class = type(system_module.get_config())
        with (
            routes_that_know_a_token(),
            patch.object(
                config_class, "update_network_security_config", return_value=None
            ) as update,
        ):
            response = wall.call(
                path, method=method, address="127.0.0.1", headers=headers, json=body
            )

        assert response.status_code == 403
        assert update.call_count == 0

    @pytest.mark.parametrize(("method", "path", "body"), GATES)
    def test_the_wall_answers_first_on_a_web_ui_that_listens_beyond_this_computer(
        self, wall: Wall, method: str, path: str, body: dict[str, Any] | None
    ) -> None:
        with routes_that_know_a_token():
            response = wall.call(
                path, method=method, address="127.0.0.1", headers=REAL_IP, json=body
            )

        assert response.status_code == 401

    def test_the_token_opens_a_route_that_takes_one(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = wall_with(monkeypatch, host="127.0.0.1")
        with routes_that_know_a_token():
            response = wall.call(
                "/api/system/open-config-file/info",
                address="127.0.0.1",
                headers={**REAL_IP, **with_token()},
            )

        assert response.status_code == 200

    def test_a_route_that_only_loopback_may_use_refuses_the_token_too(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = wall_with(monkeypatch, host="127.0.0.1")
        with routes_that_know_a_token():
            response = wall.call(
                "/api/system/api-token-info",
                address="127.0.0.1",
                headers={**REAL_IP, **with_token()},
            )

        assert response.status_code == 403

    def test_a_program_on_this_computer_is_let_in(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = wall_with(monkeypatch, host="127.0.0.1")
        with routes_that_know_a_token():
            response = wall.call("/api/system/api-token-info", address="127.0.0.1")

        assert response.status_code == 200

    def test_zero_hops_keeps_the_routes_open_to_the_traffic_of_a_local_proxy(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = wall_with(monkeypatch, host="127.0.0.1", hops=0)
        with routes_that_know_a_token():
            response = wall.call(
                "/api/system/api-token-info", address="127.0.0.1", headers=REAL_IP
            )

        assert response.status_code == 200


@dataclass
class Running:
    port: int

    def ask(
        self, headers: dict[str, str] | None = None, path: str = "/api/tasks"
    ) -> tuple[int, Any]:
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        sent = {"Host": f"ai.local:{self.port}", **(headers or {})}
        try:
            connection.request("GET", path, headers=sent)
            response = connection.getresponse()
            body = response.read()
        finally:
            connection.close()
        try:
            return response.status, json.loads(body)
        except ValueError:
            return response.status, body


@pytest.fixture
def running(monkeypatch: pytest.MonkeyPatch) -> Iterator[Running]:
    """A Web UI on every address, on a real socket. The test connects to ``127.0.0.1``."""
    ui = WebFeedbackUI(prompt="proxy", task_id="proxy", host="0.0.0.0", port=0)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    configure(ui, None)
    monkeypatch.setattr(ui, "_configured_api_token", lambda: TOKEN)
    server: BaseWSGIServer = make_server("0.0.0.0", 0, ui.app, threaded=True)
    ui.port = server.server_port
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield Running(port=server.server_port)
    finally:
        server.shutdown()
        thread.join(timeout=10)
        server.server_close()


class TestOnRealSockets:
    def test_a_program_on_this_computer_is_let_in(self, running: Running) -> None:
        status, _ = running.ask()

        assert status == 200

    @pytest.mark.parametrize("headers", NO_ADDRESS, ids=NO_ADDRESS_IDS)
    def test_a_proxy_that_does_not_name_the_visitor_is_asked_for_the_token(
        self, running: Running, headers: dict[str, str]
    ) -> None:
        status, body = running.ask(headers)

        assert status == 401
        assert body["error"] == "token_required"

    def test_the_token_lets_it_in(self, running: Running) -> None:
        status, _ = running.ask({**REAL_IP, TOKEN_HEADER: TOKEN})

        assert status == 200

    def test_a_proxy_that_names_the_visitor_decides_as_before(
        self, running: Running
    ) -> None:
        elsewhere, _ = running.ask({**PROTO, **NAMED})
        here, _ = running.ask({**PROTO, "X-Forwarded-For": "127.0.0.1"})

        assert (elsewhere, here) == (401, 200)

    def test_the_routes_that_change_settings_are_closed_to_it(
        self, running: Running
    ) -> None:
        with routes_that_know_a_token():
            hidden, _ = running.ask(REAL_IP, "/api/system/api-token-info")
            local, _ = running.ask(None, "/api/system/api-token-info")

        assert (hidden, local) == (401, 200)


class TestTheLogLine:
    def test_it_names_the_fix(
        self, wall: Wall, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        recorder = MagicMock()
        monkeypatch.setattr(web_ui_security, "logger", recorder)

        with wall.ui.app.test_request_context(
            "/", headers=REAL_IP, environ_overrides={"REMOTE_ADDR": "127.0.0.1"}
        ):
            assert wall.ui._proxy_hides_the_visitor() is True

        recorder.warning_once.assert_called_once()
        cause, message = recorder.warning_once.call_args.args
        assert cause == "proxy-hides-the-visitor"
        assert "X-Forwarded-For" in message
        assert "令牌墙" in message

    @pytest.mark.parametrize(
        ("peer", "headers", "hops"),
        [
            ("127.0.0.1", {}, None),
            ("127.0.0.1", NAMED, None),
            ("127.0.0.1", REAL_IP, 0),
            ("192.168.10.6", REAL_IP, None),
        ],
        ids=["no-header", "named", "zero-hops", "not-loopback"],
    )
    def test_nothing_is_logged_when_nothing_is_hidden(
        self,
        wall: Wall,
        monkeypatch: pytest.MonkeyPatch,
        peer: str,
        headers: dict[str, str],
        hops: int | None,
    ) -> None:
        recorder = MagicMock()
        monkeypatch.setattr(web_ui_security, "logger", recorder)
        configure(wall.ui, hops)

        with wall.ui.app.test_request_context(
            "/", headers=headers, environ_overrides={"REMOTE_ADDR": peer}
        ):
            assert wall.ui._proxy_hides_the_visitor() is False

        recorder.warning_once.assert_not_called()


class TestTheGuidesSayIt:
    @pytest.mark.parametrize(
        ("guide", "phrases"),
        [
            (
                "docs/deployment.md",
                [
                    "`X-Forwarded-Proto`, `Forwarded` or `X-Real-IP` but no usable "
                    "`X-Forwarded-For` comes from a proxy that does not say who the visitor is",
                    "treat that visitor as another computer",
                ],
            ),
            (
                "docs/deployment.zh-CN.md",
                [
                    "`X-Forwarded-Proto`、`Forwarded` 或 `X-Real-IP`，却没有可用的",
                    "没有说访问者是谁",
                    "当成另一台电脑",
                ],
            ),
            (
                "docs/configuration.md",
                [
                    "but no usable `X-Forwarded-For` comes from a proxy that does not say who the visitor is",
                    "make the proxy send `X-Forwarded-For`",
                ],
            ),
            (
                "docs/configuration.zh-CN.md",
                [
                    "却没有可用的 `X-Forwarded-For`，说明代理没有说访问者是谁",
                    "请让代理发送 `X-Forwarded-For`",
                ],
            ),
        ],
        ids=["deployment", "deployment-zh-CN", "configuration", "configuration-zh-CN"],
    )
    def test_the_guide_says_what_happens(self, guide: str, phrases: list[str]) -> None:
        flat = " ".join((REPO_ROOT / guide).read_text(encoding="utf-8").split())

        for phrase in phrases:
            assert phrase in flat, phrase

    def test_the_default_config_says_it_in_both_languages(self) -> None:
        text = (REPO_ROOT / "config.toml.default").read_text(encoding="utf-8")

        assert "却没有可用的 X-Forwarded-For，说明代理没有说访问者是谁" in text
        assert (
            "but no usable X-Forwarded-For comes from a proxy that does not say who the"
            in text
        )
