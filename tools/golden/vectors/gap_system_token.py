"""Record the literal calls of the token tests r189, r788 and r850.

The three Python tests call the helpers of `web_ui_routes/system.py` and the routes behind them
with fixed values. This recorder runs the same calls on the real helpers and the real Flask app
and keeps what Python answered, so that Rust must give the same answers for the same values.

Sets:

- `configured`: `_get_configured_api_token` for the two configs of r189 that do not raise.
- `extract`: `_extract_request_api_token` for the five header sets of r189.
- `api_authorized`: `_is_api_token_authorized` for the calls of r189 (`TestIsApiTokenAuthorized`)
  and of r788 (`TestTheComparison`). `headers` holds what WSGI hands over: text, one character
  for each byte that the client sent. A value with a character above U+00FF cannot come from a
  server. The test client of Flask can produce one, and Python then answers `False`.
- `authorized`: `_is_authorized` for the five calls of r189 (`TestIsAuthorized`).
- `validate`: the `api_token` that `_validate_network_security_config` keeps, for the five inputs
  of r189 (`TestConfigValidation`).
- `visitors`: for the eleven visitors of r850, the address that the hooks keep, whether the
  visitor is hidden behind the proxy, and whether it is this computer. `refused` is the visitor
  that the access list turns away, and `without_hook` the two checks on a request that the hook
  never saw.
- `gates`: the answer of each of the five local-only routes for each visitor of r850, with the
  number of times that the API token was rewritten, and the same routes for a remote visitor that
  shows the API token.
- `non_ascii_route`: r788 `test_a_peer_with_a_non_ascii_token_header_gets_403_not_500`. The
  status and the body that the log-level route gives a peer on the network for each of the four
  header sets. A header value with a character above U+00FF is what the test client of Flask
  allows. On the wire the same characters are their UTF-8 bytes.
- `cascade`: r200. The token and the time that `_validate_network_security_config` keeps for the
  inputs of `TestDirectNormalize`, the pair that `update_network_security_config` leaves after
  the three updates of `TestIncrementalUpdate`, and the two passes of
  `TestInvariantAndIdempotency`. `cleared_warnings` counts the warnings that say the time was
  cleared. The Python text is Chinese and the Rust text is English, so the count is what Rust
  must match.
- `redaction`: r189 `TestApiTokenRedactionBoundary`. The sections that `get_all` returns while
  a token is set, and the list of key parts that `--print-config` hides.
- `limits`: r195, r199, r188, r52b and r707 (the tests that read the decorator in the source).
  The statuses that the route gives to repeated calls from one client inside the window, and
  the answer of the first call that is refused.
- `info`: r199 `TestResponseSchema`. The answer of the token info for a token of each length, the
  reader of the config stubbed as the tests do. They pin 32 characters and 9. The edge at 16 is in
  the route and in no test.
- `persist_fail`: r195 and r707. What Python answers when the directory of the config file
  cannot be written. The tests make a method raise. A real fault gives the same 500 for the
  rotation, and the dismissal still answers 200, because its write waits.
"""

from __future__ import annotations

import os
import sys
from contextlib import contextmanager
from pathlib import Path
from typing import Any, cast
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from werkzeug.exceptions import Forbidden  # noqa: E402

from ai_intervention_agent import config_manager as cm  # noqa: E402
from ai_intervention_agent import web_ui_validators as validators  # noqa: E402
from ai_intervention_agent.config_modules import (  # noqa: E402
    network_security as ns_module,
)
from ai_intervention_agent.config_modules.network_security import (  # noqa: E402
    NetworkSecurityMixin,
)
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes import system as system_module  # noqa: E402

ASCII_TOKEN = "a-very-long-ascii-token-0123456789"
UNICODE_TOKEN = "口令口令口令口令-口令口令口令口令-口令口令"

ALLOWED = ["127.0.0.0/8", "::1/128", "203.0.113.0/24"]
TOKEN_850 = "r850-token-" + "x" * 24

UI = WebFeedbackUI(prompt="gap-system token", task_id="gap-system-token", port=0)
UI.app.config["TESTING"] = True
UI.limiter.enabled = False


def as_wsgi_sends_it(token: str) -> str:
    """The value the application sees for a header that the client wrote as UTF-8."""
    return token.encode("utf-8").decode("latin-1")


def fake_config(section: dict[str, Any]) -> Any:
    return type("FakeCfg", (), {"get_network_security_config": lambda self: section})()


def configured_cases() -> list[dict[str, Any]]:
    out = []
    for section in ({}, {"api_token": "x" * 32}):
        with patch.object(
            system_module, "get_config", return_value=fake_config(section)
        ):
            out.append(
                {
                    "test": "TestGetConfiguredApiToken",
                    "section": section,
                    "out": system_module._get_configured_api_token(),
                }
            )
    return out


def extract_cases() -> list[dict[str, Any]]:
    header_sets = [
        {"Authorization": "Bearer abc123"},
        {"Authorization": "bearer abc123"},
        {"X-API-Token": "xyz456"},
        {},
        {"Authorization": "Bearer first", "X-API-Token": "second"},
    ]
    out = []
    for headers in header_sets:
        with UI.app.test_request_context(headers=headers):
            out.append(
                {
                    "headers": headers,
                    "out": system_module._extract_request_api_token(),
                }
            )
    return out


def api_authorized_cases() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []

    def via_config(test: str, headers: dict[str, str], configured: str) -> None:
        """r189: the token comes from the config, as the route reads it."""
        with UI.app.test_request_context(headers=headers):
            with patch.object(
                system_module,
                "get_config",
                return_value=fake_config({"api_token": configured}),
            ):
                result = system_module._is_api_token_authorized()
        out.append(
            {
                "test": test,
                "configured": configured,
                "headers": headers,
                "out": result,
            }
        )

    def via_helper(test: str, configured: str, headers: dict[str, str]) -> None:
        """r788: the token is the one that `_get_configured_api_token` gives."""
        with patch.object(
            system_module, "_get_configured_api_token", lambda: configured
        ):
            with UI.app.test_request_context("/", headers=headers):
                result = system_module._is_api_token_authorized()
        out.append(
            {
                "test": test,
                "configured": configured,
                "headers": headers,
                "out": result,
            }
        )

    yone = "y" * 32
    via_config(
        "test_false_when_no_token_configured",
        {"Authorization": "Bearer anything"},
        "",
    )
    via_config(
        "test_false_when_configured_token_too_short",
        {"Authorization": "Bearer shorttoken"},
        "shorttoken",
    )
    via_config("test_false_when_client_omits_token", {}, yone)
    via_config(
        "test_false_when_client_token_mismatches", {"X-API-Token": "wrong" * 8}, yone
    )
    via_config(
        "test_true_when_client_token_matches", {"Authorization": f"Bearer {yone}"}, yone
    )

    t = ASCII_TOKEN
    ascii_test = "test_ascii_tokens_behave_as_before"
    via_helper(ascii_test, t, {"X-API-Token": t})
    via_helper(ascii_test, t, {"Authorization": f"Bearer {t}"})
    via_helper(ascii_test, t, {"X-API-Token": t + "x"})
    via_helper(ascii_test, t, {"X-API-Token": t[:-1]})
    via_helper(ascii_test, t, {})
    via_helper(ascii_test, "", {"X-API-Token": ""})
    via_helper(ascii_test, "too-short", {"X-API-Token": "too-short"})

    sent = as_wsgi_sends_it(UNICODE_TOKEN)
    unicode_test = "test_a_token_written_in_unicode_authenticates_with_its_utf8_bytes"
    via_helper(unicode_test, UNICODE_TOKEN, {"X-API-Token": sent})
    via_helper(unicode_test, UNICODE_TOKEN, {"Authorization": f"Bearer {sent}"})

    other = as_wsgi_sends_it(UNICODE_TOKEN[:-1] + "码")
    wrong_test = "test_a_wrong_unicode_token_is_refused_without_raising"
    via_helper(wrong_test, UNICODE_TOKEN, {"X-API-Token": other})
    via_helper(wrong_test, UNICODE_TOKEN, {"X-API-Token": ASCII_TOKEN})
    via_helper(wrong_test, ASCII_TOKEN, {"X-API-Token": sent})

    outside = "test_characters_outside_latin1_never_match_and_never_raise"
    for value in ["令牌", "tok\u2603en", "\U0001f511" * 20]:
        via_helper(outside, ASCII_TOKEN, {"X-API-Token": value})
        via_helper(outside, UNICODE_TOKEN, {"X-API-Token": value})
        via_helper(outside, UNICODE_TOKEN, {"Authorization": f"Bearer {value}"})

    raw_test = "test_the_utf8_text_itself_is_not_what_a_wsgi_server_hands_over"
    via_helper(raw_test, UNICODE_TOKEN, {"X-API-Token": UNICODE_TOKEN})
    return out


def authorized_cases() -> list[dict[str, Any]]:
    zone = "z" * 32
    calls = [
        ("test_loopback_without_token_passes", "127.0.0.1", None, ""),
        ("test_non_loopback_without_token_blocks", "192.168.1.5", None, ""),
        (
            "test_non_loopback_with_valid_token_passes",
            "192.168.1.5",
            {"Authorization": f"Bearer {zone}"},
            zone,
        ),
        (
            "test_non_loopback_with_invalid_token_blocks",
            "192.168.1.5",
            {"X-API-Token": "wrong" * 8},
            zone,
        ),
        (
            "test_loopback_with_invalid_token_still_passes",
            "127.0.0.1",
            {"X-API-Token": "definitely-wrong"},
            zone,
        ),
    ]
    out = []
    for test, client_ip, headers, configured in calls:
        with UI.app.test_request_context(headers=headers or {}):
            with (
                patch.object(system_module, "_get_client_ip", return_value=client_ip),
                patch.object(
                    system_module,
                    "get_config",
                    return_value=fake_config({"api_token": configured}),
                ),
            ):
                result = system_module._is_authorized()
        out.append(
            {
                "test": test,
                "client_ip": client_ip,
                "headers": headers or {},
                "configured": configured,
                "out": result,
            }
        )
    return out


class _Stub(NetworkSecurityMixin):
    """The least that `_validate_network_security_config` needs, as in r189."""

    def _get_default_config(self) -> dict[str, Any]:
        return {
            "network_security": {
                "bind_interface": "127.0.0.1",
                "allowed_networks": ["127.0.0.0/8"],
                "blocked_ips": [],
                "access_control_enabled": True,
                "api_token": "",
            }
        }

    @staticmethod
    def _coerce_bool(value: Any, default: bool = True) -> bool:
        if isinstance(value, bool):
            return value
        return default


def validate_cases() -> list[dict[str, Any]]:
    inputs = [
        ("test_empty_token_stays_empty", ""),
        ("test_short_token_dropped_as_unconfigured", "tooshort"),
        ("test_long_token_truncated_to_256", "a" * 500),
        ("test_whitespace_in_token_cleaned", "  abc\tdef\nghi" + "x" * 16 + "  "),
        ("test_non_string_token_dropped", 12345),
    ]
    stub = _Stub()
    return [
        {
            "test": test,
            "in": value,
            "out": stub._validate_network_security_config({"api_token": value})[
                "api_token"
            ],
        }
        for test, value in inputs
    ]


# peer, X-Forwarded-For, trusted_proxy_hops, the visitor, is the visitor this machine
VISITORS: list[tuple[str, str | None, int | None, str, bool]] = [
    ("127.0.0.1", None, None, "127.0.0.1", True),
    ("::1", None, None, "::1", True),
    ("127.0.0.1", "127.0.0.1", None, "127.0.0.1", True),
    ("127.0.0.1", "203.0.113.7, 127.0.0.1", None, "127.0.0.1", True),
    ("127.0.0.1", "203.0.113.7", None, "203.0.113.7", False),
    ("127.0.0.1", "127.0.0.1, 203.0.113.7", None, "203.0.113.7", False),
    ("127.0.0.1", "203.0.113.7, 192.0.2.1", 2, "203.0.113.7", False),
    ("127.0.0.1", "127.0.0.1, 192.0.2.1", 2, "127.0.0.1", True),
    ("127.0.0.1", "203.0.113.7", 0, "127.0.0.1", True),
    ("203.0.113.7", "127.0.0.1", None, "203.0.113.7", False),
    ("203.0.113.7", None, None, "203.0.113.7", False),
]

# method, path, body, status when the call is let in (nothing is changed), takes an API token
GATES: list[tuple[str, str, dict[str, Any] | None, int, bool]] = [
    ("GET", "/api/system/api-token-info", None, 200, False),
    ("POST", "/api/system/rotate-api-token", None, 200, False),
    ("POST", "/api/system/log-level", {}, 400, True),
    ("POST", "/api/system/open-config-file", {"path": 1}, 400, True),
    ("GET", "/api/system/open-config-file/info", None, 200, True),
]


def configure(hops: int | None) -> None:
    section: dict[str, Any] = {"allowed_networks": ALLOWED}
    if hops is not None:
        section["trusted_proxy_hops"] = hops
    UI.network_security_config = validators.validate_network_security_config(section)


def environ(peer: str, forwarded_for: str | None) -> dict[str, str]:
    out = {"REMOTE_ADDR": peer}
    if forwarded_for is not None:
        out["HTTP_X_FORWARDED_FOR"] = forwarded_for
    return out


def visit(
    visitor: tuple[str, str | None, int | None],
    gate: tuple[str, str, dict[str, Any] | None],
    *,
    token: bool = False,
) -> tuple[Any, int]:
    """The response, and how many times the API token was rewritten."""
    peer, forwarded_for, hops = visitor
    method, path, body = gate
    configure(hops)
    config_class = type(system_module.get_config())
    headers = {"Authorization": f"Bearer {TOKEN_850}"} if token else {}
    with (
        patch.object(
            config_class, "update_network_security_config", return_value=None
        ) as update,
        patch.object(
            config_class,
            "get_network_security_config",
            return_value={"api_token": "", "api_token_rotated_at": ""},
        ),
        patch.object(
            system_module, "_get_configured_api_token", return_value=TOKEN_850
        ),
        UI.app.test_client() as client,
    ):
        response = client.open(
            path,
            method=method,
            json=body,
            headers=headers,
            environ_overrides=environ(peer, forwarded_for),
        )
    return response, update.call_count


def visitor_cases() -> dict[str, Any]:
    rows = []
    for peer, forwarded_for, hops, client, local in VISITORS:
        configure(hops)
        with UI.app.test_request_context(
            "/api/health", environ_overrides=environ(peer, forwarded_for)
        ):
            assert UI.app.preprocess_request() is None
            seen = system_module._get_client_ip()
            assert seen == client, (seen, client)
            assert UI._current_client_ip() == client
            rows.append(
                {
                    "peer": peer,
                    "forwarded_for": forwarded_for,
                    "hops": hops,
                    "client": seen,
                    "hidden": system_module._visitor_is_hidden(),
                    "local": system_module._is_loopback_request(),
                    "expected_local": local,
                }
            )
    configure(None)
    with UI.app.test_request_context(
        "/api/health", environ_overrides=environ("198.51.100.9", None)
    ):
        try:
            UI.app.preprocess_request()
            refused_raised = False
        except Forbidden:
            refused_raised = True
        refused = {
            "peer": "198.51.100.9",
            "raised": refused_raised,
            "client": system_module._get_client_ip(),
        }

    without_hook = []
    with UI.app.test_request_context(
        "/api/system/api-token-info", environ_overrides={"REMOTE_ADDR": "127.0.0.1"}
    ):
        with patch.object(
            system_module, "_get_configured_api_token", return_value=TOKEN_850
        ):
            without_hook.append(
                {
                    "token": None,
                    "client": system_module._get_client_ip(),
                    "loopback": system_module._is_loopback_request(),
                    "authorized": system_module._is_authorized(),
                }
            )
    with UI.app.test_request_context(
        "/api/system/log-level",
        environ_overrides={"REMOTE_ADDR": "127.0.0.1"},
        headers={"Authorization": f"Bearer {TOKEN_850}"},
    ):
        with patch.object(
            system_module, "_get_configured_api_token", return_value=TOKEN_850
        ):
            without_hook.append(
                {
                    "token": TOKEN_850,
                    "client": system_module._get_client_ip(),
                    "loopback": system_module._is_loopback_request(),
                    "authorized": system_module._is_authorized(),
                }
            )
    return {"rows": rows, "refused": refused, "without_hook": without_hook}


def gate_cases() -> list[dict[str, Any]]:
    rows = []
    for peer, forwarded_for, hops, _client, local in VISITORS:
        for method, path, body, let_in, _takes_token in GATES:
            response, rewrites = visit(
                (peer, forwarded_for, hops), (method, path, body)
            )
            expected = let_in if local else 403
            assert response.status_code == expected, (peer, forwarded_for, path)
            rows.append(
                {
                    "peer": peer,
                    "forwarded_for": forwarded_for,
                    "hops": hops,
                    "token": False,
                    "method": method,
                    "path": path,
                    "body": body,
                    "status": response.status_code,
                    "rewrites": rewrites,
                }
            )
    # A remote visitor behind the proxy: nothing is rotated, and the answer names no token.
    remote = ("127.0.0.1", "203.0.113.7", None)
    response, rewrites = visit(remote, ("POST", "/api/system/rotate-api-token", None))
    answer = cast("dict[str, Any]", response.get_json())
    rows.append(
        {
            "peer": remote[0],
            "forwarded_for": remote[1],
            "hops": remote[2],
            "token": False,
            "method": "POST",
            "path": "/api/system/rotate-api-token",
            "body": None,
            "status": response.status_code,
            "rewrites": rewrites,
            "answer": answer,
        }
    )
    # The same visitor with the API token: the routes that take one let it in.
    for method, path, body, let_in, takes_token in GATES:
        response, rewrites = visit(remote, (method, path, body), token=True)
        assert response.status_code == (let_in if takes_token else 403), path
        rows.append(
            {
                "peer": remote[0],
                "forwarded_for": remote[1],
                "hops": remote[2],
                "token": True,
                "method": method,
                "path": path,
                "body": body,
                "status": response.status_code,
                "rewrites": rewrites,
            }
        )
    return rows


CLEARED = "已自动清空该时间戳"
STAMP = "2026-11-03T08:20:10.123456Z"
STAMP_OLD = "2026-10-04T08:20:10.123456Z"


@contextmanager
def capture_ns_warnings() -> Any:
    """The messages of the `logger.warning` calls of the `network_security` module."""
    captured: list[str] = []
    original = ns_module.logger.warning

    def record(msg: str, *args: Any, **kwargs: Any) -> None:
        captured.append(msg)
        original(msg, *args, **kwargs)

    with patch.object(ns_module.logger, "warning", side_effect=record):
        yield captured


def cleared(warnings: list[str]) -> int:
    return sum(1 for text in warnings if CLEARED in text)


def non_ascii_route_cases() -> list[dict[str, Any]]:
    header_sets = [
        {"X-API-Token": as_wsgi_sends_it("tökén-ünïcode")},
        {"Authorization": "Bearer " + as_wsgi_sends_it("tökén-ünïcode")},
        {"X-API-Token": "令牌"},
        {"Authorization": "Bearer 令牌"},
    ]
    UI.network_security_config = validators.validate_network_security_config(
        {"allowed_networks": ["192.168.0.0/16", "127.0.0.0/8"]}
    )
    out = []
    try:
        with patch.object(
            system_module, "_get_configured_api_token", return_value=ASCII_TOKEN
        ):
            for headers in header_sets:
                response = UI.app.test_client().post(
                    "/api/system/log-level",
                    json={"level": "WARNING"},
                    headers=headers,
                    environ_base={"REMOTE_ADDR": "192.168.1.9"},
                )
                out.append(
                    {
                        "headers": headers,
                        "status": response.status_code,
                        "body": response.get_json(),
                    }
                )
    finally:
        configure(None)
    return out


def cascade_cases() -> dict[str, Any]:
    manager = cm.get_config()
    direct = []
    inputs = [
        (
            "test_ghost_state_token_empty_rotated_at_set",
            {"api_token": "", "api_token_rotated_at": STAMP},
        ),
        (
            "test_short_token_normalized_to_empty_also_cascades",
            {"api_token": "too-short", "api_token_rotated_at": STAMP},
        ),
        (
            "test_whitespace_only_token_cascades",
            {"api_token": "   \t\n  ", "api_token_rotated_at": STAMP},
        ),
        (
            "test_valid_token_keeps_rotated_at",
            {"api_token": "x" * 32, "api_token_rotated_at": STAMP_OLD},
        ),
        (
            "test_empty_token_empty_rotated_at_no_warning",
            {"api_token": "", "api_token_rotated_at": ""},
        ),
    ]
    for test, raw in inputs:
        with capture_ns_warnings() as warnings:
            result = manager._validate_network_security_config(raw)
        direct.append(
            {
                "test": test,
                "in": raw,
                "api_token": result["api_token"],
                "rotated_at": result["api_token_rotated_at"],
                "cleared_warnings": cleared(warnings),
            }
        )

    update = []
    clear_all = {"api_token": "", "api_token_rotated_at": ""}
    updates = [
        ("test_explicit_clear_token_cascades_rotated_at", {"api_token": ""}),
        ("test_explicit_clear_both_no_ghost", clear_all),
        ("test_set_short_token_cascades", {"api_token": "short"}),
    ]
    for test, change in updates:
        manager.update_network_security_config(
            {"api_token": "y" * 32, "api_token_rotated_at": STAMP}
        )
        before = manager.get_network_security_config()
        manager.update_network_security_config(change)
        after = manager.get_network_security_config()
        update.append(
            {
                "test": test,
                "updates": change,
                "before": {
                    "api_token": before["api_token"],
                    "rotated_at": before["api_token_rotated_at"],
                },
                "api_token": after["api_token"],
                "rotated_at": after["api_token_rotated_at"],
            }
        )
        manager.update_network_security_config(clear_all)

    ghost = {"api_token": "", "api_token_rotated_at": STAMP}
    with capture_ns_warnings() as first:
        once = manager._validate_network_security_config(ghost)
    with capture_ns_warnings() as second:
        twice = manager._validate_network_security_config(once)
    idempotent = {
        "in": ghost,
        "first": {
            "api_token": once["api_token"],
            "rotated_at": once["api_token_rotated_at"],
            "cleared_warnings": cleared(first),
        },
        "second": {
            "api_token": twice["api_token"],
            "rotated_at": twice["api_token_rotated_at"],
            "cleared_warnings": cleared(second),
        },
    }
    return {"direct": direct, "update": update, "idempotent": idempotent}


def redaction_cases() -> dict[str, Any]:
    from ai_intervention_agent import server

    manager = cm.get_config()
    manager.update_network_security_config(
        {"api_token": "z" * 32, "api_token_rotated_at": ""}
    )
    try:
        sections = sorted(manager.get_all())
    finally:
        manager.update_network_security_config(
            {"api_token": "", "api_token_rotated_at": ""}
        )
    return {
        "sections": sections,
        "sensitive_key_parts": list(server._SENSITIVE_KEY_SUBSTRINGS),
    }


LIMIT_ROUTES: list[tuple[str, str, dict[str, Any] | None, int]] = [
    ("POST", "/api/system/rotate-api-token", None, 7),
    ("GET", "/api/system/api-token-info", None, 32),
    ("POST", "/api/system/log-level", {}, 32),
    ("GET", "/api/system/log-level", None, 62),
    ("GET", "/api/system/recent-logs", None, 32),
    ("POST", "/api/system/ios-a2hs-dismiss", None, 12),
]


def limits_cases() -> list[dict[str, Any]]:
    """Repeated calls from this computer to the routes that the Python tests read the limit of.

    A new Web UI keeps the limiter on. The calls are quick, so the window does not move.
    """
    ui = WebFeedbackUI(prompt="gap-system limits", task_id="gap-system-limits", port=0)
    ui.app.config["TESTING"] = True
    out = []
    try:
        for method, path, body, calls in LIMIT_ROUTES:
            client = ui.app.test_client()
            statuses = []
            refused = None
            for _ in range(calls):
                response = client.open(path, method=method, json=body)
                statuses.append(response.status_code)
                if response.status_code == 429 and refused is None:
                    refused = response.get_json()
            out.append(
                {
                    "method": method,
                    "path": path,
                    "body": body,
                    "statuses": statuses,
                    "refused": refused,
                }
            )
    finally:
        cm.get_config().update_network_security_config(
            {"api_token": "", "api_token_rotated_at": ""}
        )
        cm.get_config().update_section("web_ui", {"ios_a2hs_hint_dismissed": False})
    return out


INFO_LENGTHS = [0, 1, 9, 15, 16, 17, 32, 300]


def info_cases() -> list[dict[str, Any]]:
    out = []
    for length in INFO_LENGTHS:
        stub = {
            "bind_interface": "127.0.0.1",
            "allowed_networks": ["127.0.0.0/8", "::1/128"],
            "blocked_ips": [],
            "access_control_enabled": True,
            "api_token": "x" * length,
            "api_token_rotated_at": "",
        }
        with (
            patch.object(system_module, "_get_client_ip", return_value="127.0.0.1"),
            patch.object(
                system_module.get_config().__class__,
                "get_network_security_config",
                return_value=stub,
            ),
        ):
            response = UI.app.test_client().get("/api/system/api-token-info")
        out.append(
            {
                "length": length,
                "status": response.status_code,
                "body": response.get_json(),
            }
        )
    return out


def persist_fail_cases() -> dict[str, Any]:
    """The rotation and the dismissal when the directory of the config file is read-only."""
    config_file = Path(os.environ["AI_INTERVENTION_AGENT_CONFIG_FILE"])
    directory = config_file.parent
    manager = cm.get_config()
    token = "0123456789abcdef-token"
    manager.update_network_security_config(
        {"api_token": token, "api_token_rotated_at": ""}
    )
    configure(None)
    directory.chmod(0o500)
    try:
        probe = directory / "probe"
        try:
            probe.write_text("")
            probe.unlink()
            raise SystemExit("this user can write into a read-only directory")
        except PermissionError:
            pass
        with UI.app.test_client() as client:
            rotate = client.post("/api/system/rotate-api-token")
            dismiss = client.post("/api/system/ios-a2hs-dismiss")
        out = {
            "token": token,
            "rotate": {"status": rotate.status_code, "body": rotate.get_json()},
            "dismiss": {"status": dismiss.status_code, "body": dismiss.get_json()},
        }
    finally:
        directory.chmod(0o700)
        manager.update_network_security_config(
            {"api_token": "", "api_token_rotated_at": ""}
        )
    return out


def main() -> None:
    configured = configured_cases()
    extract = extract_cases()
    api_authorized = api_authorized_cases()
    authorized = authorized_cases()
    validate = validate_cases()
    visitors = visitor_cases()
    gates = gate_cases()
    non_ascii_route = non_ascii_route_cases()
    cascade = cascade_cases()
    redaction = redaction_cases()
    limits = limits_cases()
    info = info_cases()
    persist_fail = persist_fail_cases()
    write_vectors(
        "gap_system_token",
        {
            "token_850": TOKEN_850,
            "allowed": ALLOWED,
            "configured": configured,
            "extract": extract,
            "api_authorized": api_authorized,
            "authorized": authorized,
            "validate": validate,
            "visitors": visitors,
            "gates": gates,
            "non_ascii_route": non_ascii_route,
            "cascade": cascade,
            "redaction": redaction,
            "limits": limits,
            "info": info,
            "persist_fail": persist_fail,
        },
    )
    print(
        f"{len(configured)} configured, {len(extract)} extract, "
        f"{len(api_authorized)} api_authorized, {len(authorized)} authorized, "
        f"{len(validate)} validate, {len(visitors['rows'])} visitors, {len(gates)} gates, "
        f"{len(cascade['direct'])} cascade, {len(info)} info, rotation {persist_fail['rotate']['status']}, "
        f"dismissal {persist_fail['dismiss']['status']}"
    )


if __name__ == "__main__":
    main()
