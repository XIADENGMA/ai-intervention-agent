"""A Web UI that listens beyond this computer asks every client from outside for the API token.

The tests call the real routes behind the real ``before_request`` hooks (a Flask test client).
``REMOTE_ADDR`` says which address the request comes from.
"""

from __future__ import annotations

import json
import queue
import re
from typing import Any

import pytest
from flask import g
from flask.testing import FlaskClient

import ai_intervention_agent.web_ui_routes.auth as auth_routes
import ai_intervention_agent.web_ui_routes.task as task_module
from ai_intervention_agent import web_ui_security
from ai_intervention_agent import web_ui_validators as validators
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_auth import (
    FAILURE_WINDOW_SECONDS,
    MAX_FAILURES,
    PUBLIC_PATHS,
    SESSION_SECONDS,
    TOKEN_HEADER,
    SignInFailures,
    is_public_path,
    session_cookie_name,
    session_cookie_value,
)

TOKEN = "wall-token-0123456789-abcdefgh"
OTHER_TOKEN = "other-token-0123456789-abcdefg"
UNICODE_TOKEN = "口令口令口令口令-口令口令口令口令-口令口令"
PORT = 19190
# The name in the ``Host`` header of every call. A cookie for another name is never sent.
COOKIE_DOMAIN = "ai.local"
LAN = "192.168.10.6"
OTHER_LAN = "192.168.10.7"

# What a program on this computer is, however it got to the Web UI.
LOOPBACK = ["127.0.0.1", "::1", "::ffff:127.0.0.1"]

# Every route that is public, by function name: files that every installation serves in the same
# way, the two health routes, and the route that turns a token into a cookie.
PUBLIC_ROUTES = {
    "favicon",
    "serve_webmanifest",
    "serve_offline_html",
    "serve_notification_service_worker",
    "health_check",
    "system_health",
    "sign_in",
    "serve_fonts",
    "serve_icons",
    "serve_sounds",
    "serve_css",
    "serve_js",
    "serve_locales",
    "serve_lottie",
}


class Clock:
    def __init__(self) -> None:
        self.now = 1000.0

    def __call__(self) -> float:
        return self.now

    def advance(self, seconds: float) -> None:
        self.now += seconds


class Wall:
    """One Web UI that listens on ``host``, and the way to call it from any address."""

    def __init__(
        self,
        monkeypatch: pytest.MonkeyPatch,
        *,
        host: str = "0.0.0.0",
        token: str = TOKEN,
        port: int = PORT,
    ) -> None:
        self.token = token
        self.port = port
        self.clock = Clock()
        self.ui = WebFeedbackUI(
            prompt="token wall", task_id="token-wall", host=host, port=port
        )
        self.ui.app.config["TESTING"] = True
        self.ui.limiter.enabled = False
        self.ui._sign_in_failures = SignInFailures(clock=self.clock)
        monkeypatch.setattr(self.ui, "_configured_api_token", lambda: self.token)

    def client(self) -> FlaskClient:
        return self.ui.app.test_client()

    def call(
        self,
        path: str,
        *,
        method: str = "GET",
        client: FlaskClient | None = None,
        address: str = LAN,
        forwarded_for: str | None = None,
        headers: dict[str, str] | None = None,
        **kwargs: Any,
    ) -> Any:
        sent = {"Host": f"ai.local:{self.port}", **(headers or {})}
        if forwarded_for is not None:
            sent["X-Forwarded-For"] = forwarded_for
        # ``buffered`` reads the whole answer, so a file that a static route opened is closed.
        kwargs.setdefault("buffered", True)
        return (client or self.client()).open(
            path,
            method=method,
            headers=sent,
            environ_overrides={"REMOTE_ADDR": address},
            **kwargs,
        )

    def set_cookie(self, client: FlaskClient, value: str) -> None:
        """Put a session cookie into the jar of a browser that visits this Web UI by name."""
        client.set_cookie(session_cookie_name(self.port), value, domain=COOKIE_DOMAIN)

    def sign_in(
        self,
        typed: Any = TOKEN,
        *,
        client: FlaskClient | None = None,
        address: str = LAN,
        **kwargs: Any,
    ) -> Any:
        return self.call(
            "/api/session",
            method="POST",
            client=client,
            address=address,
            json={"token": typed},
            **kwargs,
        )


@pytest.fixture(autouse=True)
def a_computer_with_no_network_cards(monkeypatch: pytest.MonkeyPatch) -> None:
    """``LAN`` and ``OTHER_LAN`` are other devices, also on a computer that has such an address.

    A Web UI that listens on every address counts the addresses of this computer's network cards
    as this computer. These tests are about the clients that are not, so the computer has no
    cards. ``test_this_computers_own_address_is_this_computer`` has the cards.
    """
    monkeypatch.setattr(web_ui_security, "this_computer_hosts", list)


@pytest.fixture
def wall(monkeypatch: pytest.MonkeyPatch) -> Wall:
    return Wall(monkeypatch)


def with_token(token: str = TOKEN) -> dict[str, str]:
    return {TOKEN_HEADER: token}


def cookie_flags(response: Any) -> dict[str, str]:
    """The attributes of the one ``Set-Cookie`` header, as ``name -> value`` (flags give ``""``)."""
    header = response.headers.getlist("Set-Cookie")
    assert len(header) == 1
    parts = [part.strip() for part in header[0].split(";")]
    name, _, value = parts[0].partition("=")
    flags = {"name": name, "value": value}
    for part in parts[1:]:
        key, _, setting = part.partition("=")
        flags[key.lower()] = setting
    return flags


class TestWhoNeedsTheToken:
    @pytest.mark.parametrize("address", LOOPBACK)
    def test_this_computer_needs_no_token(self, wall: Wall, address: str) -> None:
        assert wall.call("/api/tasks", address=address).status_code == 200

    def test_another_address_needs_one(self, wall: Wall) -> None:
        response = wall.call("/api/tasks")

        assert response.status_code == 401
        assert response.get_json()["error"] == "token_required"

    @pytest.mark.parametrize("host", ["0.0.0.0", "::", LAN])
    def test_a_web_ui_that_listens_beyond_this_computer_asks(
        self, monkeypatch: pytest.MonkeyPatch, host: str
    ) -> None:
        wall = Wall(monkeypatch, host=host)

        assert wall.call("/api/tasks").status_code == 401

    @pytest.mark.parametrize("host", ["127.0.0.1", "localhost", "::1"])
    def test_a_web_ui_that_listens_on_this_computer_only_asks_nobody(
        self, monkeypatch: pytest.MonkeyPatch, host: str
    ) -> None:
        wall = Wall(monkeypatch, host=host)

        assert wall.call("/api/tasks").status_code == 200

    def test_a_web_ui_that_listens_on_this_computer_only_has_no_use_for_a_token(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch, host="127.0.0.1", token="")

        assert wall.call("/api/tasks").status_code == 200
        assert wall.call("/api/tasks", address=OTHER_LAN).status_code == 200

    def test_a_visitor_behind_a_proxy_on_this_computer_is_judged_by_his_own_address(
        self, wall: Wall
    ) -> None:
        stranger = wall.call("/api/tasks", address="127.0.0.1", forwarded_for=LAN)
        local = wall.call("/api/tasks", address="127.0.0.1", forwarded_for="127.0.0.1")
        plain = wall.call("/api/tasks", address="127.0.0.1")

        assert stranger.status_code == 401
        assert local.status_code == 200
        assert plain.status_code == 200

    def test_a_visitor_behind_a_proxy_can_show_the_token(self, wall: Wall) -> None:
        response = wall.call(
            "/api/tasks",
            address="127.0.0.1",
            forwarded_for=LAN,
            headers=with_token(),
        )

        assert response.status_code == 200

    def test_a_header_that_says_127_0_0_1_does_not_make_a_client_local(
        self, wall: Wall
    ) -> None:
        response = wall.call("/api/tasks", address=LAN, forwarded_for="127.0.0.1")

        assert response.status_code == 401

    def test_a_proxy_that_writes_127_0_0_1_first_does_not_make_a_visitor_local(
        self, wall: Wall
    ) -> None:
        response = wall.call(
            "/api/tasks", address="127.0.0.1", forwarded_for=f"127.0.0.1, {LAN}"
        )

        assert response.status_code == 401

    def test_the_main_page_comes_to_this_computer_without_a_token(
        self, wall: Wall
    ) -> None:
        response = wall.call("/", address="127.0.0.1")

        assert response.status_code == 200
        assert b'id="sign-in-form"' not in response.data


class TestShowingTheToken:
    def test_the_api_token_header_lets_a_client_in(self, wall: Wall) -> None:
        assert wall.call("/api/tasks", headers=with_token()).status_code == 200

    def test_a_bearer_token_lets_a_client_in(self, wall: Wall) -> None:
        headers = {"Authorization": f"Bearer {TOKEN}"}

        assert wall.call("/api/tasks", headers=headers).status_code == 200

    def test_a_token_in_unicode_lets_a_client_in(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch, token=UNICODE_TOKEN)
        sent = UNICODE_TOKEN.encode("utf-8").decode("latin-1")

        assert wall.call("/api/tasks", headers=with_token(sent)).status_code == 200

    def test_a_wrong_token_does_not(self, wall: Wall) -> None:
        response = wall.call("/api/tasks", headers=with_token(OTHER_TOKEN))

        assert response.status_code == 401
        assert response.get_json()["error"] == "invalid_token"

    def test_a_token_that_is_one_character_off_does_not(self, wall: Wall) -> None:
        response = wall.call("/api/tasks", headers=with_token(TOKEN[:-1] + "!"))

        assert response.get_json()["error"] == "invalid_token"

    def test_a_proxy_login_header_is_not_a_token(self, wall: Wall) -> None:
        response = wall.call(
            "/api/tasks", headers={"Authorization": "Basic dXNlcjpwYXNz"}
        )

        assert response.get_json()["error"] == "token_required"

    def test_a_wrong_bearer_token_is_not_saved_by_a_right_api_token_header(
        self, wall: Wall
    ) -> None:
        response = wall.call(
            "/api/tasks",
            headers={"Authorization": f"Bearer {OTHER_TOKEN}", **with_token()},
        )

        assert response.status_code == 401

    @pytest.mark.parametrize("sent", ["令牌", "\u2603" * 20, "\ud800"])
    def test_a_token_that_is_not_a_header_value_gets_401_and_not_500(
        self, wall: Wall, sent: str
    ) -> None:
        response = wall.call("/api/tasks", headers=with_token(sent))

        assert response.status_code == 401

    def test_an_empty_token_counts_as_no_token(self, wall: Wall) -> None:
        response = wall.call("/api/tasks", headers=with_token(""))

        assert response.get_json()["error"] == "token_required"

    def test_the_answer_is_not_kept_by_a_cache(self, wall: Wall) -> None:
        response = wall.call("/api/tasks")

        assert response.headers["Cache-Control"] == "no-store"

    def test_the_answer_tells_a_program_how_to_show_the_token(self, wall: Wall) -> None:
        response = wall.call("/api/tasks")

        assert response.headers["WWW-Authenticate"].startswith("Bearer")
        message = response.get_json()["message"]
        assert "Authorization: Bearer" in message
        assert "X-API-Token" in message

    def test_a_right_token_is_never_written_to_the_answer(self, wall: Wall) -> None:
        response = wall.call("/api/tasks", headers=with_token(OTHER_TOKEN))

        assert TOKEN not in response.get_data(as_text=True)
        assert OTHER_TOKEN not in response.get_data(as_text=True)


class TestNoTokenSet:
    @pytest.fixture
    def bare(self, monkeypatch: pytest.MonkeyPatch) -> Wall:
        return Wall(monkeypatch, token="")

    def test_a_client_from_outside_gets_401_with_the_command_that_makes_a_token(
        self, bare: Wall
    ) -> None:
        response = bare.call("/api/tasks")

        assert response.status_code == 401
        body = response.get_json()
        assert body["error"] == "token_not_configured"
        assert (
            f"curl -X POST http://127.0.0.1:{PORT}/api/system/rotate-api-token"
            in body["message"]
        )

    def test_a_header_does_not_help(self, bare: Wall) -> None:
        response = bare.call(
            "/api/tasks", headers=with_token("anything-at-all-1234567")
        )

        assert response.get_json()["error"] == "token_not_configured"

    def test_this_computer_is_not_asked(self, bare: Wall) -> None:
        assert bare.call("/api/tasks", address="127.0.0.1").status_code == 200

    def test_the_page_says_how_to_make_a_token(self, bare: Wall) -> None:
        response = bare.call("/")
        html = response.get_data(as_text=True)

        assert response.status_code == 401
        assert 'id="sign-in-form"' not in html
        assert f"http://127.0.0.1:{PORT}/api/system/rotate-api-token" in html
        assert 'data-token-configured="no"' in html

    def test_signing_in_says_the_same(self, bare: Wall) -> None:
        response = bare.sign_in()

        assert response.status_code == 401
        assert response.get_json()["error"] == "token_not_configured"

    def test_the_page_offers_the_command_for_a_web_ui_on_every_address(
        self, bare: Wall
    ) -> None:
        html = bare.call("/").get_data(as_text=True)
        before_the_script = html.split("<script", 1)[0]

        assert 'data-can-make-token-here="yes"' in html
        assert "rotate-api-token" in before_the_script
        assert "config.toml" not in before_the_script

    def test_a_token_that_is_too_short_counts_as_not_set(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch, token="short")

        assert wall.call("/api/tasks", headers=with_token("short")).status_code == 401


class TestNoTokenSetOnOneAddress:
    """A Web UI on one LAN address does not answer on 127.0.0.1, so the command cannot work."""

    @pytest.fixture
    def bare(self, monkeypatch: pytest.MonkeyPatch) -> Wall:
        return Wall(monkeypatch, host=LAN, token="")

    def test_the_json_answer_names_the_file_and_not_the_command(
        self, bare: Wall
    ) -> None:
        response = bare.call("/api/tasks")

        assert response.status_code == 401
        body = response.get_json()
        assert body["error"] == "token_not_configured"
        assert "config.toml" in body["message"]
        assert "[network_security]" in body["message"]
        assert "api_token" in body["message"]
        assert LAN in body["message"]
        assert "MCP server" in body["message"]
        assert "rotate-api-token" not in body["message"]
        assert "127.0.0.1" not in body["message"]

    def test_the_page_names_the_file_and_not_the_command(self, bare: Wall) -> None:
        response = bare.call("/")
        html = response.get_data(as_text=True)

        assert response.status_code == 401
        assert 'data-token-configured="no"' in html
        assert 'data-can-make-token-here="no"' in html
        assert "config.toml" in html.split("<script", 1)[0]
        assert "rotate-api-token" not in html.split("<script", 1)[0]
        assert 'id="sign-in-form"' not in html

    def test_a_token_in_the_file_opens_the_door(self, bare: Wall) -> None:
        bare.token = TOKEN

        assert bare.call("/api/tasks", headers=with_token()).status_code == 200

    def test_a_cookie_from_the_time_before_the_token_was_removed_does_not_work(
        self, wall: Wall
    ) -> None:
        client = wall.client()
        assert wall.sign_in(client=client).status_code == 200
        assert wall.call("/api/tasks", client=client).status_code == 200

        wall.token = ""

        response = wall.call("/api/tasks", client=client)
        assert response.status_code == 401
        assert response.get_json()["error"] == "token_not_configured"


class TestPublicPaths:
    @pytest.mark.parametrize(
        "path",
        [
            "/api/health",
            "/api/system/health",
            "/favicon.ico",
            "/manifest.webmanifest",
            "/offline.html",
            "/notification-service-worker.js",
            "/static/css/main.css",
            "/static/js/app.js",
            "/static/locales/en.json",
            "/icons/icon.svg",
        ],
    )
    def test_the_path_answers_a_client_without_a_token(
        self, wall: Wall, path: str
    ) -> None:
        response = wall.call(path)

        assert response.status_code not in (401, 429)

    def test_the_health_route_says_ok(self, wall: Wall) -> None:
        response = wall.call("/api/health")

        assert response.status_code == 200
        assert response.get_json()["status"] == "ok"

    @pytest.mark.parametrize(
        "path",
        [
            "//api/tasks",
            "/api//tasks",
            "/api/tasks/",
            "/%61pi/tasks",
            "/api/health/../tasks",
            "/api/health/",
            "/API/TASKS",
            "/static",
            "/static/",
            "/static/other/file.txt",
            "/static//js/app.js",
            "/apidocs/",
        ],
    )
    def test_a_path_that_only_looks_like_a_public_one_is_not(
        self, wall: Wall, path: str
    ) -> None:
        assert wall.call(path).status_code == 401

    def test_a_path_with_dots_under_a_public_prefix_reaches_no_other_route(
        self, wall: Wall
    ) -> None:
        for path in (
            "/static/js/../../api/tasks",
            "/static/js/..%2f..%2fapi%2ftasks",
            "/icons/..%2fapi%2ftasks",
        ):
            response = wall.call(path)

            assert response.status_code in (400, 404), path
            assert b'"tasks"' not in response.data, path

    def test_an_unknown_path_asks_for_the_token_first(self, wall: Wall) -> None:
        assert wall.call("/no/such/page").status_code == 401
        assert wall.call("/no/such/page", address="127.0.0.1").status_code == 404

    def test_the_preflight_of_a_browser_gets_through(self, wall: Wall) -> None:
        response = wall.call(
            "/api/tasks",
            method="OPTIONS",
            headers={
                "Origin": f"http://ai.local:{PORT}",
                "Access-Control-Request-Method": "GET",
            },
        )

        assert response.status_code != 401


class TestEveryRouteIsBehindTheWall:
    """The wall is one hook for the whole app, so a route that is added later is behind it too."""

    @staticmethod
    def sample_path(rule: str) -> str:
        return re.sub(r"<int:[^>]+>", "1", re.sub(r"<(?!int:)[^>]+>", "x", rule))

    def test_the_routes_that_are_open_are_exactly_the_public_ones(
        self, wall: Wall
    ) -> None:
        open_routes = {
            rule.endpoint
            for rule in wall.ui.app.url_map.iter_rules()
            if is_public_path(self.sample_path(rule.rule))
        }

        assert open_routes == PUBLIC_ROUTES

    def test_every_other_route_refuses_a_client_without_a_token(
        self, wall: Wall
    ) -> None:
        refused: list[str] = []
        for rule in wall.ui.app.url_map.iter_rules():
            path = self.sample_path(rule.rule)
            if is_public_path(path):
                continue
            for method in sorted((rule.methods or set()) - {"OPTIONS"}):
                response = wall.call(path, method=method)
                if response.status_code != 401:
                    refused.append(f"{method} {path} -> {response.status_code}")

        assert refused == []

    def test_every_other_route_refuses_a_wrong_token_too(self, wall: Wall) -> None:
        for rule in wall.ui.app.url_map.iter_rules():
            path = self.sample_path(rule.rule)
            if is_public_path(path):
                continue
            for method in sorted((rule.methods or set()) - {"OPTIONS", "HEAD"}):
                response = wall.call(
                    path, method=method, headers=with_token(OTHER_TOKEN)
                )
                assert response.status_code == 401, f"{method} {path}"
                wall.clock.advance(FAILURE_WINDOW_SECONDS)

    @pytest.mark.parametrize(
        ("method", "path"),
        [
            ("POST", "/api/close"),
            ("POST", "/api/lease"),
            ("POST", "/api/lease/release"),
            ("GET", "/api/events"),
            ("GET", "/api/get-notification-config"),
            ("POST", "/api/update-notification-config"),
            ("POST", "/api/update-feedback-config"),
            ("POST", "/api/tasks/any/submit"),
            ("GET", "/api/system/recent-logs"),
            ("POST", "/api/system/rotate-api-token"),
        ],
    )
    def test_the_routes_that_read_or_change_much_are_behind_it(
        self, wall: Wall, method: str, path: str
    ) -> None:
        response = wall.call(path, method=method, json={} if method == "POST" else None)

        assert response.status_code == 401

    def test_every_public_path_names_a_real_route(self, wall: Wall) -> None:
        adapter = wall.ui.app.url_map.bind(f"ai.local:{PORT}")
        for path in sorted(PUBLIC_PATHS):
            methods = {"GET", "POST"}
            matched = False
            for method in methods:
                try:
                    adapter.match(path, method=method)
                    matched = True
                except Exception as error:
                    matched = matched or type(error).__name__ == "MethodNotAllowed"
            assert matched, path

    def test_the_token_wall_runs_after_the_access_control_and_before_the_other_hooks(
        self, wall: Wall
    ) -> None:
        hooks = [
            getattr(function, "__name__", "")
            for function in wall.ui.app.before_request_funcs[None]
        ]

        assert hooks.count("require_token_from_remote_clients") == 1
        wall_at = hooks.index("require_token_from_remote_clients")
        assert hooks.index("check_ip_and_generate_nonce") < wall_at
        assert hooks.index("reject_cross_origin_writes") < wall_at
        assert hooks.index("_ensure_task_queue_hooks_for_task_requests") > wall_at


class TestSigningIn:
    def test_the_right_token_gives_a_cookie_and_the_cookie_lets_the_browser_in(
        self, wall: Wall
    ) -> None:
        client = wall.client()
        assert wall.call("/api/tasks", client=client).status_code == 401

        response = wall.sign_in(client=client)

        assert response.status_code == 200
        assert response.get_json() == {"status": "success"}
        assert wall.call("/api/tasks", client=client).status_code == 200

    def test_the_main_page_follows_the_sign_in(self, wall: Wall) -> None:
        client = wall.client()
        before = wall.call("/", client=client)
        wall.sign_in(client=client)
        after = wall.call("/", client=client)

        assert before.status_code == 401
        assert b'id="sign-in-form"' in before.data
        assert after.status_code == 200
        assert b'id="sign-in-form"' not in after.data

    def test_the_cookie_is_a_session_proof_and_not_the_token(self, wall: Wall) -> None:
        flags = cookie_flags(wall.sign_in())

        assert flags["name"] == session_cookie_name(PORT)
        assert flags["value"] == session_cookie_value(TOKEN)
        assert TOKEN not in flags["value"]

    def test_the_cookie_cannot_be_read_by_a_script_and_lives_30_days(
        self, wall: Wall
    ) -> None:
        flags = cookie_flags(wall.sign_in())

        assert "httponly" in flags
        assert flags["samesite"] == "Lax"
        assert flags["path"] == "/"
        assert flags["max-age"] == str(SESSION_SECONDS) == str(30 * 24 * 60 * 60)
        assert "secure" not in flags

    def test_the_cookie_is_secure_when_the_page_came_over_https(
        self, wall: Wall
    ) -> None:
        response = wall.sign_in(base_url=f"https://ai.local:{PORT}")

        assert "secure" in cookie_flags(response)

    def test_the_response_to_a_sign_in_is_not_kept_by_a_cache(self, wall: Wall) -> None:
        assert wall.sign_in().headers["Cache-Control"] == "no-store"

    def test_a_typed_token_loses_spaces_and_line_breaks_at_the_ends(
        self, wall: Wall
    ) -> None:
        assert wall.sign_in(f"  {TOKEN}\n").status_code == 200

    def test_a_token_in_unicode_signs_in(self, monkeypatch: pytest.MonkeyPatch) -> None:
        wall = Wall(monkeypatch, token=UNICODE_TOKEN)

        assert wall.sign_in(UNICODE_TOKEN).status_code == 200

    @pytest.mark.parametrize(
        "typed",
        [
            OTHER_TOKEN,
            "",
            "   ",
            None,
            7,
            ["x"],
            {"token": TOKEN},
            TOKEN + "x",
            TOKEN.upper(),
        ],
    )
    def test_anything_but_the_token_is_401(self, wall: Wall, typed: Any) -> None:
        response = wall.sign_in(typed)

        assert response.status_code == 401
        assert response.get_json()["error"] == "invalid_token"
        assert response.headers.getlist("Set-Cookie") == []

    def test_a_body_that_is_not_json_is_400(self, wall: Wall) -> None:
        response = wall.call(
            "/api/session",
            method="POST",
            data="token=" + TOKEN,
            headers={"Content-Type": "application/x-www-form-urlencoded"},
        )

        assert response.status_code == 400
        assert response.get_json()["error"] == "invalid_json"

    def test_a_json_body_that_is_not_an_object_is_400(self, wall: Wall) -> None:
        response = wall.call("/api/session", method="POST", json=[TOKEN])

        assert response.status_code == 400
        assert response.get_json()["error"] == "invalid_body"

    def test_a_get_is_not_a_sign_in(self, wall: Wall) -> None:
        assert wall.call(f"/api/session?token={TOKEN}").status_code == 405

    def test_the_token_in_the_query_of_a_page_is_not_a_token(self, wall: Wall) -> None:
        response = wall.call(f"/api/tasks?token={TOKEN}&api_token={TOKEN}")

        assert response.status_code == 401

    def test_a_cookie_for_another_token_does_not_work(self, wall: Wall) -> None:
        client = wall.client()
        wall.set_cookie(client, session_cookie_value(OTHER_TOKEN))

        response = wall.call("/api/tasks", client=client)

        assert response.status_code == 401
        assert response.get_json()["error"] == "token_required"

    def test_a_new_token_signs_every_browser_out(self, wall: Wall) -> None:
        client = wall.client()
        wall.sign_in(client=client)
        assert wall.call("/api/tasks", client=client).status_code == 200

        wall.token = OTHER_TOKEN

        assert wall.call("/api/tasks", client=client).status_code == 401
        assert wall.sign_in(OTHER_TOKEN, client=client).status_code == 200
        assert wall.call("/api/tasks", client=client).status_code == 200

    def test_the_raw_token_as_a_cookie_does_not_work(self, wall: Wall) -> None:
        client = wall.client()
        wall.set_cookie(client, TOKEN)

        assert wall.call("/api/tasks", client=client).status_code == 401

    def test_a_cookie_that_a_test_puts_into_the_jar_is_sent(self, wall: Wall) -> None:
        """The control of the cookie tests: without it they could pass because no cookie goes out."""
        client = wall.client()
        wall.set_cookie(client, session_cookie_value(TOKEN))

        assert wall.call("/api/tasks", client=client).status_code == 200

    @pytest.mark.parametrize("address", ["127.0.0.1", "::1"])
    def test_this_computer_can_sign_in_too_and_gets_no_surprise(
        self, wall: Wall, address: str
    ) -> None:
        assert wall.sign_in(address=address).status_code == 200


class TestTheSignInPage:
    def test_a_browser_gets_a_page_and_not_json(self, wall: Wall) -> None:
        response = wall.call("/")

        assert response.status_code == 401
        assert response.mimetype == "text/html"
        assert response.headers["Content-Type"].startswith("text/html")
        html = response.get_data(as_text=True)
        assert 'id="sign-in-form"' in html
        assert 'data-token-configured="yes"' in html
        assert 'data-wait-seconds="0"' in html

    def test_the_page_does_not_hold_the_token(self, wall: Wall) -> None:
        html = wall.call("/").get_data(as_text=True)

        assert TOKEN not in html
        assert session_cookie_value(TOKEN) not in html

    def test_the_page_is_not_kept_by_a_cache_and_asks_for_a_token(
        self, wall: Wall
    ) -> None:
        response = wall.call("/")

        assert response.headers["Cache-Control"] == "no-store"
        assert response.headers["WWW-Authenticate"].startswith("Bearer")

    def test_the_script_of_the_page_has_the_nonce_that_the_policy_allows(
        self, wall: Wall
    ) -> None:
        response = wall.call("/")
        nonce = re.search(
            r"'nonce-([^']+)'", response.headers["Content-Security-Policy"]
        )
        assert nonce is not None

        assert f'<script nonce="{nonce.group(1)}">' in response.get_data(as_text=True)

    def test_the_page_signs_in_through_the_session_route_and_reads_the_link_fragment(
        self, wall: Wall
    ) -> None:
        html = wall.call("/").get_data(as_text=True)

        assert 'fetch("/api/session"' in html
        assert "window.location.hash" in html
        assert "window.history.replaceState" in html
        assert "window.location.reload()" in html

    def test_the_page_comes_for_a_page_that_has_a_query(self, wall: Wall) -> None:
        response = wall.call("/?task_id=abc&lang=zh-CN")

        assert response.status_code == 401
        assert b'id="sign-in-form"' in response.data

    def test_a_head_request_gets_the_status_and_no_body(self, wall: Wall) -> None:
        response = wall.call("/", method="HEAD")

        assert response.status_code == 401
        assert response.data == b""

    def test_a_script_gets_json_from_an_api_path_even_when_it_asks_for_html(
        self, wall: Wall
    ) -> None:
        response = wall.call("/api/tasks", headers={"Accept": "text/html"})

        assert response.status_code == 401
        assert response.is_json

    def test_the_page_knows_three_languages(self, wall: Wall) -> None:
        html = wall.call("/").get_data(as_text=True)

        for marker in (
            '"zh-CN"',
            '"zh-TW"',
            "登录后使用这个 Web UI",
            "登入後使用這個 Web UI",
        ):
            assert marker in html

    def test_a_client_that_waits_gets_the_seconds_on_the_page(self, wall: Wall) -> None:
        for _ in range(MAX_FAILURES):
            wall.call("/api/tasks", headers=with_token(OTHER_TOKEN))
        wall.clock.advance(15)

        response = wall.call("/")

        assert response.status_code == 429
        assert b'data-wait-seconds="45"' in response.data


class TestTooManyWrongTokens:
    def fail(self, wall: Wall, times: int, *, address: str = LAN) -> None:
        for _ in range(times):
            response = wall.call(
                "/api/tasks", address=address, headers=with_token(OTHER_TOKEN)
            )
            assert response.status_code == 401

    def test_the_wrong_tokens_after_the_last_free_one_wait(self, wall: Wall) -> None:
        self.fail(wall, MAX_FAILURES)

        response = wall.call("/api/tasks", headers=with_token(OTHER_TOKEN))

        assert response.status_code == 429
        body = response.get_json()
        assert body["error"] == "too_many_attempts"
        assert "60 seconds" in body["message"]
        assert response.headers["Retry-After"] == "60"
        assert response.headers["Cache-Control"] == "no-store"

    def test_the_right_token_waits_too_while_the_client_waits(self, wall: Wall) -> None:
        self.fail(wall, MAX_FAILURES)

        response = wall.call("/api/tasks", headers=with_token())

        assert response.status_code == 429

    def test_the_wait_counts_down(self, wall: Wall) -> None:
        self.fail(wall, MAX_FAILURES)
        wall.clock.advance(25.5)

        response = wall.call("/api/tasks", headers=with_token())

        assert response.headers["Retry-After"] == "35"

    def test_the_client_gets_in_when_the_wait_is_over(self, wall: Wall) -> None:
        self.fail(wall, MAX_FAILURES)
        wall.clock.advance(FAILURE_WINDOW_SECONDS)

        assert wall.call("/api/tasks", headers=with_token()).status_code == 200

    def test_the_wrong_tokens_of_one_client_cost_another_nothing(
        self, wall: Wall
    ) -> None:
        self.fail(wall, MAX_FAILURES)

        assert (
            wall.call("/api/tasks", address=OTHER_LAN, headers=with_token()).status_code
            == 200
        )

    def test_this_computer_is_never_made_to_wait(self, wall: Wall) -> None:
        for _ in range(MAX_FAILURES * 2):
            wall.call(
                "/api/tasks", address="127.0.0.1", headers=with_token(OTHER_TOKEN)
            )

        assert wall.call("/api/tasks", address="127.0.0.1").status_code == 200

    def test_a_right_token_clears_the_count(self, wall: Wall) -> None:
        for _ in range(3):
            self.fail(wall, MAX_FAILURES - 1)
            assert wall.call("/api/tasks", headers=with_token()).status_code == 200

    def test_a_right_sign_in_clears_the_count(self, wall: Wall) -> None:
        for _ in range(3):
            for _ in range(MAX_FAILURES - 1):
                assert wall.sign_in(OTHER_TOKEN).status_code == 401
            assert wall.sign_in().status_code == 200

    def test_the_sign_in_route_counts_wrong_tokens_too(self, wall: Wall) -> None:
        for _ in range(MAX_FAILURES):
            assert wall.sign_in(OTHER_TOKEN).status_code == 401

        wrong = wall.sign_in(OTHER_TOKEN)
        right = wall.sign_in()

        assert wrong.status_code == 429
        assert right.status_code == 429
        assert right.get_json()["error"] == "too_many_attempts"
        assert right.headers.getlist("Set-Cookie") == []

    def test_a_wrong_token_in_a_header_and_in_the_sign_in_share_the_count(
        self, wall: Wall
    ) -> None:
        self.fail(wall, MAX_FAILURES // 2)
        for _ in range(MAX_FAILURES - MAX_FAILURES // 2):
            assert wall.sign_in(OTHER_TOKEN).status_code == 401

        assert wall.call("/api/tasks", headers=with_token()).status_code == 429

    def test_a_missing_token_is_not_counted(self, wall: Wall) -> None:
        for _ in range(MAX_FAILURES * 3):
            assert wall.call("/api/tasks").status_code == 401

        assert wall.call("/api/tasks", headers=with_token()).status_code == 200

    def test_a_cookie_that_no_longer_fits_is_not_counted(self, wall: Wall) -> None:
        client = wall.client()
        wall.set_cookie(client, session_cookie_value(OTHER_TOKEN))
        for _ in range(MAX_FAILURES * 3):
            assert wall.call("/api/tasks", client=client).status_code == 401

        assert wall.call("/api/tasks", headers=with_token()).status_code == 200

    def test_each_visitor_behind_a_proxy_has_his_own_count(self, wall: Wall) -> None:
        for _ in range(MAX_FAILURES):
            wall.call(
                "/api/tasks",
                address="127.0.0.1",
                forwarded_for=LAN,
                headers=with_token(OTHER_TOKEN),
            )

        blocked = wall.call(
            "/api/tasks", address="127.0.0.1", forwarded_for=LAN, headers=with_token()
        )
        free = wall.call(
            "/api/tasks",
            address="127.0.0.1",
            forwarded_for=OTHER_LAN,
            headers=with_token(),
        )

        assert blocked.status_code == 429
        assert free.status_code == 200

    def test_the_table_does_not_grow_without_end(
        self, wall: Wall, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr("ai_intervention_agent.web_ui_auth.MAX_TRACKED_CLIENTS", 8)

        for number in range(1, 40):
            wall.call(
                "/api/tasks",
                address=f"192.168.20.{number}",
                headers=with_token(OTHER_TOKEN),
            )

        assert len(wall.ui._sign_in_failures._failures) <= 8


class TestTheOtherGuardsStillApply:
    def test_a_blocked_address_is_refused_even_with_the_token(self, wall: Wall) -> None:
        wall.ui.network_security_config = validators.validate_network_security_config(
            {"blocked_ips": [LAN]}
        )

        response = wall.call("/api/tasks", headers=with_token())

        assert response.status_code == 403
        assert (
            wall.call("/api/tasks", address=OTHER_LAN, headers=with_token()).status_code
            == 200
        )

    def test_an_address_outside_the_allowed_networks_is_refused_even_with_the_token(
        self, wall: Wall
    ) -> None:
        wall.ui.network_security_config = validators.validate_network_security_config(
            {"allowed_networks": ["127.0.0.0/8"]}
        )

        assert wall.call("/api/tasks", headers=with_token()).status_code == 403

    def test_a_write_from_another_site_is_refused_even_with_the_token(
        self, wall: Wall
    ) -> None:
        response = wall.call(
            "/api/tasks/any/close",
            method="POST",
            headers={**with_token(), "Origin": "https://evil.example"},
            json={},
        )

        assert response.status_code == 403
        assert response.get_json()["error"] == "cross_origin_write_blocked"

    def test_a_write_from_another_site_cannot_sign_in(self, wall: Wall) -> None:
        response = wall.call(
            "/api/session",
            method="POST",
            headers={"Origin": "https://evil.example", "Sec-Fetch-Site": "cross-site"},
            json={"token": TOKEN},
        )

        assert response.status_code == 403
        assert response.headers.getlist("Set-Cookie") == []

    def test_a_host_that_is_not_trusted_is_refused_before_the_token_is_read(
        self, wall: Wall
    ) -> None:
        response = wall.call(
            "/api/tasks", headers={"Host": "evil.example", **with_token()}
        )

        assert response.status_code == 400

    def test_the_local_only_system_routes_keep_their_own_rule(self, wall: Wall) -> None:
        response = wall.call(
            "/api/system/log-level",
            method="POST",
            headers=with_token(),
            json={"level": "INFO"},
        )

        assert response.status_code == 403


class TestTheStartupNotice:
    class Recorder:
        def __init__(self) -> None:
            self.lines: list[tuple[str, str]] = []

        def info(self, message: str, *args: Any, **kwargs: Any) -> None:
            self.lines.append(("info", message))

        def warning(self, message: str, *args: Any, **kwargs: Any) -> None:
            self.lines.append(("warning", message))

        def warning_once(
            self, cause: str, message: str, *args: Any, **kwargs: Any
        ) -> None:
            self.lines.append(("warning", message))

        def debug(self, message: str, *args: Any, **kwargs: Any) -> None:
            self.lines.append(("debug", message))

    def start(
        self, monkeypatch: pytest.MonkeyPatch, host: str, token: str
    ) -> list[tuple[str, str]]:
        recorder = self.Recorder()
        monkeypatch.setattr(auth_routes, "logger", recorder)
        monkeypatch.setattr(
            auth_routes.AuthRoutesMixin, "_configured_api_token", lambda self: token
        )
        WebFeedbackUI(prompt="notice", task_id="notice", host=host, port=19191)
        return recorder.lines

    def test_no_token_on_a_wide_address_gives_a_warning_with_the_command(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        lines = self.start(monkeypatch, "0.0.0.0", "")

        assert [level for level, _ in lines] == ["warning"]
        text = lines[0][1]
        assert "0.0.0.0" in text
        assert "network_security.api_token" in text
        assert "curl -X POST http://127.0.0.1:19191/api/system/rotate-api-token" in text

    def test_a_token_on_a_wide_address_gives_one_line_of_information(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        lines = self.start(monkeypatch, "0.0.0.0", TOKEN)

        assert [level for level, _ in lines] == ["info"]
        assert TOKEN not in lines[0][1]

    def test_no_token_on_one_address_gives_a_warning_with_the_file_and_not_the_command(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        lines = self.start(monkeypatch, LAN, "")

        assert [level for level, _ in lines] == ["warning"]
        text = lines[0][1]
        assert LAN in text
        assert "MCP" in text
        assert "config.toml" in text
        assert "[network_security]" in text
        assert "rotate-api-token" not in text

    @pytest.mark.parametrize("host", ["127.0.0.1", "localhost", "::1"])
    def test_a_loopback_address_gives_no_line_at_all(
        self, monkeypatch: pytest.MonkeyPatch, host: str
    ) -> None:
        assert self.start(monkeypatch, host, "") == []

    def test_the_first_refused_client_is_a_warning_and_the_rest_are_not(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch, token="")
        recorder = self.Recorder()
        monkeypatch.setattr(auth_routes, "logger", recorder)

        wall.call("/api/tasks")
        wall.call("/api/tasks")

        assert [level for level, _ in recorder.lines] == ["warning", "warning"]

    def test_a_wrong_token_is_a_warning_that_does_not_show_either_token(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch)
        recorder = self.Recorder()
        monkeypatch.setattr(auth_routes, "logger", recorder)

        wall.call("/api/tasks", headers=with_token(OTHER_TOKEN))

        assert [level for level, _ in recorder.lines] == ["warning"]
        text = recorder.lines[0][1]
        assert LAN in text
        assert TOKEN not in text
        assert OTHER_TOKEN not in text

    def test_a_missing_token_is_only_a_debug_line(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch)
        recorder = self.Recorder()
        monkeypatch.setattr(auth_routes, "logger", recorder)

        wall.call("/api/tasks")

        assert [level for level, _ in recorder.lines] == ["debug"]


class TestTheRateLimiterKeepsTheWaitOfTheWall:
    """The rate limiter adds ``Retry-After`` to a ``429``. It must not replace the wait of the wall."""

    # No window of the rate limiter is this long, so a wait that comes from it shows at once.
    LONG_WAIT = 3600.0

    def limited_wall(self, monkeypatch: pytest.MonkeyPatch) -> Wall:
        wall = Wall(monkeypatch)
        wall.ui.limiter.enabled = True
        wall.ui._sign_in_failures = SignInFailures(
            window_seconds=self.LONG_WAIT, clock=wall.clock
        )
        for _ in range(MAX_FAILURES):
            wall.call("/api/tasks", headers=with_token(OTHER_TOKEN))
        return wall

    def test_a_page_that_has_the_default_limits_gets_the_wait_of_the_wall(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = self.limited_wall(monkeypatch)

        response = wall.call("/")

        assert response.status_code == 429
        assert response.headers["Retry-After"] == "3600"

    def test_a_route_that_has_its_own_limit_gets_the_wait_of_the_wall(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = self.limited_wall(monkeypatch)

        response = wall.sign_in()

        assert response.status_code == 429
        assert response.get_json()["error"] == "too_many_attempts"
        assert response.headers["Retry-After"] == "3600"

    def test_the_limiter_still_sets_the_wait_of_its_own_429(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch)
        wall.ui.limiter.enabled = True
        answers = [wall.sign_in() for _ in range(31)]

        assert [answer.status_code for answer in answers[:30]] == [200] * 30
        assert answers[30].status_code == 429
        assert answers[30].get_json() == {"error": "rate_limit_exceeded"}
        assert 1 <= int(answers[30].headers["Retry-After"]) <= 60


class TestTheCookieSurvivesARestart:
    def test_a_new_web_ui_with_the_same_token_accepts_the_old_cookie(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        first = Wall(monkeypatch)
        value = cookie_flags(first.sign_in())["value"]

        second = Wall(monkeypatch)
        client = second.client()
        second.set_cookie(client, value)

        assert second.call("/api/tasks", client=client).status_code == 200

    def test_the_cookie_value_does_not_depend_on_the_port_or_the_address(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        a = cookie_flags(Wall(monkeypatch, port=19192).sign_in())["value"]
        b = cookie_flags(
            Wall(monkeypatch, port=19193, host=LAN).sign_in(address=OTHER_LAN)
        )["value"]

        assert a == b

    def test_two_web_uis_on_one_host_do_not_overwrite_each_others_cookie(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        a = cookie_flags(Wall(monkeypatch, port=19192).sign_in())
        b = cookie_flags(Wall(monkeypatch, port=19193).sign_in())

        assert a["name"] != b["name"]

    def test_the_cookie_of_another_web_ui_does_not_open_this_one(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        value = cookie_flags(Wall(monkeypatch, port=19193).sign_in())["value"]
        wall = Wall(monkeypatch, port=19192)
        client = wall.client()
        client.set_cookie(session_cookie_name(19193), value, domain=COOKIE_DOMAIN)

        assert wall.call("/api/tasks", client=client).status_code == 401


def test_the_json_the_wall_answers_has_the_same_keys_for_every_error(
    wall: Wall,
) -> None:
    answers = [
        wall.call("/api/tasks"),
        wall.call("/api/tasks", headers=with_token(OTHER_TOKEN)),
    ]
    for _ in range(MAX_FAILURES):
        wall.call("/api/tasks", headers=with_token(OTHER_TOKEN))
    answers.append(wall.call("/api/tasks"))

    assert [response.status_code for response in answers] == [401, 401, 429]
    for response in answers:
        body = json.loads(response.get_data(as_text=True))
        assert set(body) == {"success", "error", "message"}
        assert body["success"] is False


class ScriptedQueue:
    """What one open event stream waits on: events, quiet times and steps of the test.

    ``queue.Empty`` stands for 25 seconds without an event. A callable runs, and then the next
    item is used. When the items are used up, the stream is told to end.
    """

    def __init__(self, items: list[Any]) -> None:
        self.items = list(items)

    def get(self, timeout: float | None = None) -> Any:
        while self.items:
            item = self.items.pop(0)
            if item is queue.Empty:
                raise queue.Empty
            if callable(item):
                item()
                continue
            return item
        return task_module._SSE_DISCONNECT_SENTINEL


class ScriptedBus:
    """The bus of one test: it hands the stream a queue that the test scripted."""

    def __init__(self, items: list[Any]) -> None:
        self.queue = ScriptedQueue(items)
        self.heartbeats = 0
        self.unsubscribed = 0

    def subscribe(self, after_id: int | None = None) -> ScriptedQueue:
        return self.queue

    def unsubscribe(self, subscriber: Any) -> None:
        self.unsubscribed += 1

    def bump_heartbeat(self) -> None:
        self.heartbeats += 1

    def record_emit_to_deliver_latency_ns(self, nanoseconds: int) -> None:
        pass


def task_event(number: int) -> dict[str, Any]:
    data = {"task_id": f"task-{number}", "old_status": None, "new_status": "pending"}
    return {"id": number, "type": "task_changed", "data": data}


def open_stream(
    monkeypatch: pytest.MonkeyPatch,
    wall: Wall,
    items: list[Any],
    **call: Any,
) -> tuple[str, ScriptedBus]:
    """Open ``/api/events``, let the scripted queue run, and give back what the client read."""
    bus = ScriptedBus(items)
    monkeypatch.setattr(task_module, "_sse_bus", bus)
    response = wall.call("/api/events", **call)
    assert response.status_code == 200
    return response.get_data(as_text=True), bus


class TestAnOpenStreamEndsWhenTheTokenChanges:
    """The wall checks a token when a request starts. A stream lasts for hours."""

    def change_token(self, wall: Wall, token: str) -> Any:
        return lambda: setattr(wall, "token", token)

    def test_a_client_that_still_has_the_token_gets_every_event(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall
    ) -> None:
        body, bus = open_stream(
            monkeypatch,
            wall,
            [task_event(1), queue.Empty, task_event(2)],
            headers=with_token(),
        )

        assert "task-1" in body and "task-2" in body
        assert bus.heartbeats == 1

    def test_the_stream_ends_at_the_next_event_after_the_token_changed(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall
    ) -> None:
        items = [
            task_event(1),
            self.change_token(wall, OTHER_TOKEN),
            task_event(2),
            task_event(3),
        ]

        body, bus = open_stream(monkeypatch, wall, items, headers=with_token())

        assert "task-1" in body
        assert "task-2" not in body and "task-3" not in body
        assert bus.queue.items == [task_event(3)]
        assert bus.unsubscribed == 1

    def test_a_quiet_stream_ends_at_its_next_heartbeat_without_sending_it(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall
    ) -> None:
        items = [
            queue.Empty,
            self.change_token(wall, OTHER_TOKEN),
            queue.Empty,
            queue.Empty,
        ]

        body, bus = open_stream(monkeypatch, wall, items, headers=with_token())

        assert body.count("event: heartbeat") == 1
        assert bus.heartbeats == 1
        assert bus.queue.items == [queue.Empty]
        assert bus.unsubscribed == 1

    def test_a_stream_that_a_browser_opened_with_its_cookie_ends_too(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall
    ) -> None:
        browser = wall.client()
        wall.set_cookie(browser, session_cookie_value(TOKEN))
        items = [
            task_event(1),
            self.change_token(wall, OTHER_TOKEN),
            task_event(2),
        ]

        body, _ = open_stream(monkeypatch, wall, items, client=browser)

        assert "task-1" in body
        assert "task-2" not in body

    def test_the_stream_ends_when_the_token_is_taken_away(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall
    ) -> None:
        items = [task_event(1), self.change_token(wall, ""), task_event(2)]

        body, _ = open_stream(monkeypatch, wall, items, headers=with_token())

        assert "task-1" in body
        assert "task-2" not in body

    def test_a_new_token_that_the_client_does_not_have_ends_the_stream_at_once(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall
    ) -> None:
        # The first event after the change is the one that the old token must not receive.
        items = [self.change_token(wall, OTHER_TOKEN), task_event(1)]

        body, bus = open_stream(monkeypatch, wall, items, headers=with_token())

        assert "task-1" not in body
        assert bus.queue.items == []

    @pytest.mark.parametrize("address", LOOPBACK)
    def test_a_stream_on_this_computer_goes_on(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall, address: str
    ) -> None:
        items = [
            self.change_token(wall, OTHER_TOKEN),
            task_event(1),
            queue.Empty,
            task_event(2),
        ]

        body, bus = open_stream(monkeypatch, wall, items, address=address)

        assert "task-1" in body and "task-2" in body
        assert bus.heartbeats == 1

    def test_a_web_ui_that_listens_on_this_computer_only_never_ends_a_stream(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        wall = Wall(monkeypatch, host="127.0.0.1")
        items = [self.change_token(wall, ""), task_event(1), queue.Empty]

        body, bus = open_stream(monkeypatch, wall, items)

        assert "task-1" in body
        assert bus.heartbeats == 1

    def test_a_stream_keeps_the_token_that_it_started_with(
        self, monkeypatch: pytest.MonkeyPatch, wall: Wall
    ) -> None:
        # A token that changes and then changes back is the token that the stream showed.
        items = [
            self.change_token(wall, OTHER_TOKEN),
            self.change_token(wall, TOKEN),
            task_event(1),
        ]

        body, _ = open_stream(monkeypatch, wall, items, headers=with_token())

        assert "task-1" in body


class TestTheGuardOfAnOpenStream:
    def guard(self, wall: Wall, address: str = LAN, **request: Any) -> Any:
        with wall.ui.app.test_request_context(
            "/api/events", environ_overrides={"REMOTE_ADDR": address}, **request
        ):
            g.client_ip = address
            return wall.ui._open_stream_guard()

    def test_there_is_no_guard_for_a_client_on_this_computer(self, wall: Wall) -> None:
        assert self.guard(wall, "127.0.0.1") is None

    def test_there_is_no_guard_when_the_web_ui_listens_on_this_computer_only(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        assert self.guard(Wall(monkeypatch, host="localhost")) is None

    def test_a_guard_answers_for_the_token_that_the_client_showed(
        self, wall: Wall
    ) -> None:
        by_header = self.guard(wall, headers=with_token())
        by_bearer = self.guard(wall, headers={"Authorization": f"Bearer {TOKEN}"})

        assert by_header() is True
        assert by_bearer() is True
        wall.token = OTHER_TOKEN
        assert by_header() is False
        assert by_bearer() is False

    def test_a_guard_answers_for_the_cookie_that_the_client_showed(
        self, wall: Wall
    ) -> None:
        name = session_cookie_name(wall.port)
        guard = self.guard(
            wall, headers={"Cookie": f"{name}={session_cookie_value(TOKEN)}"}
        )

        assert guard() is True
        wall.token = OTHER_TOKEN
        assert guard() is False

    def test_a_guard_says_no_for_a_client_that_showed_nothing(self, wall: Wall) -> None:
        # The hook never lets such a request start a stream; the guard agrees.
        assert self.guard(wall)() is False

    def test_a_guard_says_no_when_no_token_is_set(self, wall: Wall) -> None:
        guard = self.guard(wall, headers=with_token())
        wall.token = ""

        assert guard() is False
