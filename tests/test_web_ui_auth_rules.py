"""The rules of the token wall without Flask: addresses, paths, tokens, cookies, wrong tokens."""

from __future__ import annotations

from collections.abc import Callable

import pytest

import ai_intervention_agent.web_ui_auth as auth
from ai_intervention_agent.web_ui_auth import (
    FAILURE_WINDOW_SECONDS,
    MAX_FAILURES,
    PUBLIC_PATH_PREFIXES,
    PUBLIC_PATHS,
    SESSION_COOKIE_PREFIX,
    TOKEN_HEADER,
    SignInFailures,
    bind_host_is_loopback,
    bind_host_is_wildcard,
    configured_api_token,
    credentials_match,
    extract_presented_token,
    is_loopback_address,
    is_public_path,
    session_cookie_matches,
    session_cookie_name,
    session_cookie_value,
    token_header_for,
    token_matches,
    typed_token_matches,
)

TOKEN = "rules-token-0123456789-abcdef"
OTHER = "other-token-0123456789-abcdef"
UNICODE_TOKEN = "口令口令口令口令-口令口令口令口令-口令口令"


def as_wsgi_hands_it_over(token: str) -> str:
    """A header that the client wrote as UTF-8 reaches the program as latin-1 text."""
    return token.encode("utf-8").decode("latin-1")


class TestAddressesOfThisComputer:
    @pytest.mark.parametrize(
        "value",
        [
            "127.0.0.1",
            "127.0.0.2",
            "127.255.255.254",
            "::1",
            "::ffff:127.0.0.1",
            "localhost",
            " LocalHost ",
        ],
    )
    def test_these_are_this_computer(self, value: str) -> None:
        assert is_loopback_address(value)

    @pytest.mark.parametrize(
        "value",
        [
            "",
            " ",
            "192.168.10.6",
            "10.0.0.1",
            "0.0.0.0",
            "::",
            "::ffff:192.168.10.6",
            "fe80::1",
            "ai.local",
            "not an address",
            "127.0.0.1.example.com",
        ],
    )
    def test_these_are_not(self, value: str) -> None:
        assert not is_loopback_address(value)

    @pytest.mark.parametrize(
        "host", ["127.0.0.1", "localhost", "::1", "[::1]", " 127.0.0.1 "]
    )
    def test_a_web_ui_on_these_hosts_listens_on_this_computer_only(
        self, host: str
    ) -> None:
        assert bind_host_is_loopback(host)

    @pytest.mark.parametrize(
        "host", ["0.0.0.0", "::", "[::]", "192.168.10.6", "ai.local", "example.com", ""]
    )
    def test_a_web_ui_on_any_other_host_listens_beyond_it(self, host: str) -> None:
        assert not bind_host_is_loopback(host)


class TestWebUiThatListensOnEveryAddress:
    @pytest.mark.parametrize("host", ["0.0.0.0", "::", "[::]", " 0.0.0.0 ", ""])
    def test_these_hosts_mean_every_address(self, host: str) -> None:
        assert bind_host_is_wildcard(host)

    @pytest.mark.parametrize(
        "host",
        ["127.0.0.1", "::1", "localhost", "192.168.10.6", "ai.local", "fe80::1"],
    )
    def test_these_hosts_mean_one_address(self, host: str) -> None:
        assert not bind_host_is_wildcard(host)


class TestPublicPaths:
    @pytest.mark.parametrize("path", sorted(PUBLIC_PATHS))
    def test_each_listed_path_is_public(self, path: str) -> None:
        assert is_public_path(path)

    @pytest.mark.parametrize("prefix", PUBLIC_PATH_PREFIXES)
    def test_each_file_below_a_listed_prefix_is_public(self, prefix: str) -> None:
        assert is_public_path(prefix + "anything.bin")

    @pytest.mark.parametrize(
        "path",
        [
            "/",
            "/api/tasks",
            "/api/events",
            "/api/config",
            "/api/close",
            "/api/lease",
            "/api/get-notification-config",
            "/api/system/recent-logs",
            "/api/health/",
            "/api/healthz",
            "/api/session/extra",
            "/static",
            "/static/",
            "/static/other/file.txt",
            "/staticjs/app.js",
            "/apidocs/",
            "/static/js",
            "/Static/js/app.js",
        ],
    )
    def test_everything_else_is_not(self, path: str) -> None:
        assert not is_public_path(path)

    def test_the_health_routes_and_the_sign_in_route_are_the_only_api_paths(
        self,
    ) -> None:
        assert {path for path in PUBLIC_PATHS if path.startswith("/api/")} == {
            "/api/health",
            "/api/system/health",
            "/api/session",
        }


class TestReadingTheTokenFromHeaders:
    def test_a_bearer_token_is_read(self) -> None:
        assert extract_presented_token({"Authorization": f"Bearer {TOKEN}"}) == TOKEN

    def test_the_word_bearer_is_not_case_sensitive(self) -> None:
        assert extract_presented_token({"Authorization": f"bEaReR {TOKEN}"}) == TOKEN

    def test_the_api_token_header_is_read(self) -> None:
        assert extract_presented_token({TOKEN_HEADER: f"  {TOKEN} "}) == TOKEN

    def test_a_bearer_token_comes_before_the_api_token_header(self) -> None:
        headers = {"Authorization": f"Bearer {OTHER}", TOKEN_HEADER: TOKEN}
        assert extract_presented_token(headers) == OTHER

    @pytest.mark.parametrize(
        "headers",
        [
            {},
            {"Authorization": ""},
            {"Authorization": "Bearer "},
            {"Authorization": "Basic dXNlcjpwYXNz"},
            {"Authorization": "Bearer"},
            {TOKEN_HEADER: "   "},
        ],
    )
    def test_no_token_gives_an_empty_text(self, headers: dict[str, str]) -> None:
        assert extract_presented_token(headers) == ""

    def test_a_proxy_login_does_not_hide_the_api_token_header(self) -> None:
        headers = {"Authorization": "Basic dXNlcjpwYXNz", TOKEN_HEADER: TOKEN}
        assert extract_presented_token(headers) == TOKEN


class TestComparingTokens:
    def test_the_right_token_matches(self) -> None:
        assert token_matches(TOKEN, TOKEN)
        assert typed_token_matches(TOKEN, TOKEN)

    @pytest.mark.parametrize(
        "presented", ["", TOKEN + "x", TOKEN[:-1], OTHER, "x" * 40]
    )
    def test_another_text_does_not(self, presented: str) -> None:
        assert not token_matches(TOKEN, presented)
        assert not typed_token_matches(TOKEN, presented)

    @pytest.mark.parametrize("configured", ["", "short", "x" * 15])
    def test_a_token_that_is_not_set_or_too_short_matches_nothing(
        self, configured: str
    ) -> None:
        assert not token_matches(configured, configured)
        assert not typed_token_matches(configured, configured)
        assert not token_matches(configured, "")

    def test_a_typed_token_loses_its_outer_whitespace(self) -> None:
        assert typed_token_matches(TOKEN, f"  {TOKEN}\n")
        assert not token_matches(TOKEN, f" {TOKEN}")

    def test_a_header_carries_the_utf8_bytes_as_latin1_text(self) -> None:
        sent = as_wsgi_hands_it_over(UNICODE_TOKEN)
        assert token_matches(UNICODE_TOKEN, sent)
        assert not token_matches(UNICODE_TOKEN, UNICODE_TOKEN)

    def test_a_typed_token_is_real_text(self) -> None:
        assert typed_token_matches(UNICODE_TOKEN, UNICODE_TOKEN)
        assert not typed_token_matches(
            UNICODE_TOKEN, as_wsgi_hands_it_over(UNICODE_TOKEN)
        )

    @pytest.mark.parametrize("value", ["令牌", "tok\u2603en", "\U0001f511" * 20])
    def test_text_that_cannot_be_a_header_never_matches_and_never_raises(
        self, value: str
    ) -> None:
        assert not token_matches(TOKEN, value)
        assert not token_matches(UNICODE_TOKEN, value)

    def test_a_lone_surrogate_in_a_typed_token_never_raises(self) -> None:
        assert not typed_token_matches(TOKEN, "\ud800" * 20)
        assert not typed_token_matches("\ud800" * 20, TOKEN)


class TestTheSessionCookie:
    def test_the_value_is_not_the_token(self) -> None:
        value = session_cookie_value(TOKEN)

        assert TOKEN not in value
        assert len(value) == 64
        assert int(value, 16) >= 0

    def test_the_same_token_always_gives_the_same_value(self) -> None:
        assert session_cookie_value(TOKEN) == session_cookie_value(TOKEN)

    def test_another_token_gives_another_value(self) -> None:
        assert session_cookie_value(TOKEN) != session_cookie_value(OTHER)

    def test_a_cookie_matches_only_the_token_that_made_it(self) -> None:
        cookie = session_cookie_value(TOKEN)

        assert session_cookie_matches(TOKEN, cookie)
        assert not session_cookie_matches(OTHER, cookie)

    @pytest.mark.parametrize("cookie", ["", "x", TOKEN, "é" * 64, "\ud800"])
    def test_other_text_is_not_a_cookie(self, cookie: str) -> None:
        assert not session_cookie_matches(TOKEN, cookie)

    @pytest.mark.parametrize("token", ["", "short"])
    def test_without_a_usable_token_no_cookie_is_valid(self, token: str) -> None:
        assert not session_cookie_matches(token, session_cookie_value(token))

    def test_a_token_in_unicode_makes_a_cookie(self) -> None:
        assert session_cookie_matches(
            UNICODE_TOKEN, session_cookie_value(UNICODE_TOKEN)
        )

    def test_the_cookie_has_a_name_that_says_what_it_is_and_which_web_ui_it_is_for(
        self,
    ) -> None:
        assert SESSION_COOKIE_PREFIX == "aiia_session"
        assert session_cookie_name(8080) == "aiia_session_8080"

    def test_two_web_uis_on_one_host_have_two_cookie_names(self) -> None:
        assert session_cookie_name(8080) != session_cookie_name(8081)


class TestWhatAClientShowed:
    """A request passes with the token header or with the session cookie, one of the two."""

    def test_the_header_alone_is_enough(self) -> None:
        assert credentials_match(TOKEN, TOKEN, "")

    def test_the_cookie_alone_is_enough(self) -> None:
        assert credentials_match(TOKEN, "", session_cookie_value(TOKEN))

    def test_a_wrong_header_does_not_cancel_a_right_cookie(self) -> None:
        assert credentials_match(TOKEN, OTHER, session_cookie_value(TOKEN))

    def test_a_wrong_cookie_does_not_cancel_a_right_header(self) -> None:
        assert credentials_match(TOKEN, TOKEN, session_cookie_value(OTHER))

    def test_nothing_is_not_enough(self) -> None:
        assert not credentials_match(TOKEN, "", "")

    def test_wrong_things_are_not_enough(self) -> None:
        assert not credentials_match(TOKEN, OTHER, session_cookie_value(OTHER))

    def test_the_old_token_and_its_cookie_stop_working_when_the_token_changes(
        self,
    ) -> None:
        assert not credentials_match(OTHER, TOKEN, session_cookie_value(TOKEN))

    @pytest.mark.parametrize("configured", ["", "short"])
    def test_without_a_usable_token_nothing_matches(self, configured: str) -> None:
        assert not credentials_match(
            configured, configured, session_cookie_value(configured)
        )

    def test_a_header_that_is_not_latin_1_matches_nothing_and_raises_nothing(
        self,
    ) -> None:
        assert not credentials_match(TOKEN, "\u53e3\u4ee4" * 8, "")


class Clock:
    def __init__(self) -> None:
        self.now = 1000.0

    def __call__(self) -> float:
        return self.now

    def advance(self, seconds: float) -> None:
        self.now += seconds


class TestCountingWrongTokens:
    def make(self) -> tuple[SignInFailures, Clock]:
        clock = Clock()
        return SignInFailures(clock=clock), clock

    def test_a_client_that_never_failed_does_not_wait(self) -> None:
        failures, _ = self.make()

        assert failures.wait_seconds("192.168.10.6") == 0.0

    def test_a_few_wrong_tokens_cost_nothing(self) -> None:
        failures, _ = self.make()
        for _ in range(MAX_FAILURES - 1):
            failures.record_failure("a")

        assert failures.wait_seconds("a") == 0.0

    def test_the_last_allowed_wrong_token_starts_the_wait(self) -> None:
        failures, clock = self.make()
        for _ in range(MAX_FAILURES):
            failures.record_failure("a")
        clock.advance(20.0)

        assert failures.wait_seconds("a") == pytest.approx(
            FAILURE_WINDOW_SECONDS - 20.0
        )

    def test_the_wait_ends_when_the_oldest_wrong_token_is_old_enough(self) -> None:
        failures, clock = self.make()
        for _ in range(MAX_FAILURES):
            failures.record_failure("a")
        clock.advance(FAILURE_WINDOW_SECONDS)

        assert failures.wait_seconds("a") == 0.0

    def test_wrong_tokens_spread_over_a_longer_time_never_start_a_wait(self) -> None:
        failures, clock = self.make()
        for _ in range(MAX_FAILURES * 3):
            failures.record_failure("a")
            clock.advance(FAILURE_WINDOW_SECONDS / (MAX_FAILURES - 1) + 0.01)

        assert failures.wait_seconds("a") == 0.0

    def test_a_right_token_clears_the_count(self) -> None:
        failures, _ = self.make()
        for _ in range(MAX_FAILURES):
            failures.record_failure("a")

        failures.clear("a")

        assert failures.wait_seconds("a") == 0.0
        for _ in range(MAX_FAILURES - 1):
            failures.record_failure("a")
        assert failures.wait_seconds("a") == 0.0

    def test_clearing_a_client_that_never_failed_does_nothing(self) -> None:
        failures, _ = self.make()

        failures.clear("nobody")

        assert failures.wait_seconds("nobody") == 0.0

    def test_each_client_has_its_own_count(self) -> None:
        failures, _ = self.make()
        for _ in range(MAX_FAILURES):
            failures.record_failure("a")

        assert failures.wait_seconds("a") > 0
        assert failures.wait_seconds("b") == 0.0

    def test_the_table_keeps_at_most_the_allowed_number_of_clients(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(auth, "MAX_TRACKED_CLIENTS", 4)
        failures, _ = self.make()

        for number in range(10):
            failures.record_failure(f"client-{number}")

        assert len(failures._failures) == 4
        assert "client-9" in failures._failures
        assert "client-0" not in failures._failures

    def test_a_full_table_drops_the_clients_whose_wrong_tokens_expired_first(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(auth, "MAX_TRACKED_CLIENTS", 3)
        failures, clock = self.make()
        failures.record_failure("old")
        clock.advance(FAILURE_WINDOW_SECONDS + 1)
        failures.record_failure("new-1")
        failures.record_failure("new-2")

        failures.record_failure("new-3")

        assert set(failures._failures) == {"new-1", "new-2", "new-3"}

    def test_a_client_that_waits_can_still_be_asked_again(self) -> None:
        failures, clock = self.make()
        for _ in range(MAX_FAILURES):
            failures.record_failure("a")
        first = failures.wait_seconds("a")
        clock.advance(5.0)

        assert failures.wait_seconds("a") == pytest.approx(first - 5.0)

    def test_a_client_that_waited_can_be_made_to_wait_again(self) -> None:
        failures, clock = self.make()
        for _ in range(MAX_FAILURES):
            failures.record_failure("a")
        clock.advance(FAILURE_WINDOW_SECONDS + 1)
        assert failures.wait_seconds("a") == 0.0

        for _ in range(MAX_FAILURES):
            failures.record_failure("a")

        assert failures.wait_seconds("a") == pytest.approx(FAILURE_WINDOW_SECONDS)

    def test_wrong_tokens_that_are_too_old_are_forgotten(self) -> None:
        failures, clock = self.make()
        for _ in range(MAX_FAILURES - 1):
            failures.record_failure("a")
        clock.advance(FAILURE_WINDOW_SECONDS + 1)

        failures.record_failure("a")

        assert len(failures._failures["a"]) == 1


class FakeConfig:
    def __init__(self, section: object) -> None:
        self.section = section

    def get_network_security_config(self) -> object:
        return self.section


class TestReadingTheConfiguredToken:
    def test_the_token_is_read_from_the_network_security_section(self) -> None:
        assert configured_api_token(lambda: FakeConfig({"api_token": TOKEN})) == TOKEN

    @pytest.mark.parametrize(
        "section",
        [{}, {"api_token": ""}, {"api_token": None}, {"api_token": 7}, [], None],
    )
    def test_anything_else_is_not_set(self, section: object) -> None:
        assert configured_api_token(lambda: FakeConfig(section)) == ""

    def test_a_configuration_that_cannot_be_read_is_not_set(self) -> None:
        def broken() -> FakeConfig:
            raise RuntimeError("no configuration today")

        assert configured_api_token(broken) == ""


class TestTheHeaderForAWebUi:
    def config(self, token: str = TOKEN) -> Callable[[], FakeConfig]:
        return lambda: FakeConfig({"api_token": token})

    @pytest.mark.parametrize(
        "host",
        [
            "127.0.0.1",
            "127.0.0.2",
            "localhost",
            "::1",
            "[::1]",
            "0.0.0.0",
            "::",
            " localhost ",
        ],
    )
    def test_a_web_ui_on_this_computer_never_gets_the_token(self, host: str) -> None:
        assert token_header_for(host, self.config()) == {}

    @pytest.mark.parametrize(
        "host", ["192.168.10.6", "10.1.2.3", "ai.local", "example.com"]
    )
    def test_any_other_web_ui_gets_it(self, host: str) -> None:
        assert token_header_for(host, self.config()) == {TOKEN_HEADER: TOKEN}

    def test_without_a_token_nothing_is_sent(self) -> None:
        assert token_header_for("192.168.10.6", self.config("")) == {}
