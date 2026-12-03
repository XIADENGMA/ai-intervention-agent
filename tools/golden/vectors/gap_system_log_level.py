"""Record the log-level helpers and routes with the values of `test_system_log_level_runtime_r188.py`.

The Python test calls `get_current_log_level` and `apply_runtime_log_level` with fixed values,
and calls `GET` and `POST /api/system/log-level` on a Flask test client. The vector `logging_level`
already holds the helpers for a long list of names. This recorder holds the exact calls of the test
and the answers of the real views, so that a Rust test can name each Python test and make its
assertions on the answer of Rust.

- `helper`: runs of the two helpers. Each run starts with the root logger at WARNING, as the route
  tests do. An operation is `{"set": name}` (the answer is `{"ok": result}` or `{"error": text}`)
  or `{"get": true}` (the answer is the snapshot). `tests` names the Python tests that the run
  stands for.
- `routes`: calls of the real views. Each starts with the root logger at WARNING. A row has the
  `method`, the address of the `peer`, the JSON `body` (or null), the `status` and `answer`, and
  `root_after`, the level of the root logger once the call is done.

The Python test makes a visitor from the network by patching `_get_client_ip`. The recorder sends
the call from that address instead, which is what the Rust test sends, and checks that the two
ways give the same answer in Python.
"""

from __future__ import annotations

import contextlib
import logging
import sys
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import enhanced_logging as el  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes import system as system_module  # noqa: E402

PATH = "/api/system/log-level"
LOOPBACK = "127.0.0.1"
NETWORK = "192.168.1.5"

HELPER: list[tuple[list[str], list[dict[str, Any]]]] = [
    (
        [
            "TestGetLogLevelHelper.test_returns_three_required_fields",
            "TestGetLogLevelHelper.test_level_fields_are_string_not_int",
            "TestGetLogLevelHelper.test_valid_levels_contains_all_five_enums",
        ],
        [{"get": True}],
    ),
    (
        ["TestApplyRuntimeLogLevel.test_accepts_uppercase_enum"],
        [{"set": "INFO"}, {"get": True}],
    ),
    (
        ["TestApplyRuntimeLogLevel.test_case_insensitive"],
        [{"set": "debug"}, {"get": True}, {"set": "WaRnInG"}, {"get": True}],
    ),
    (
        ["TestApplyRuntimeLogLevel.test_invalid_level_raises_value_error"],
        [{"get": True}, {"set": "LOUD"}, {"get": True}],
    ),
    (
        ["TestApplyRuntimeLogLevel.test_returns_old_and_new_level_names"],
        [{"set": "WARNING"}, {"set": "ERROR"}],
    ),
    (
        ["TestApplyRuntimeLogLevel.test_root_logger_level_updates_immediately"],
        [{"set": "CRITICAL"}, {"get": True}, {"set": "DEBUG"}, {"get": True}],
    ),
]

# tests, method, peer, body
Call = tuple[list[str], str, str, Any]
ROUTES: list[Call] = [
    (
        ["TestGetLogLevelEndpoint.test_get_returns_200_for_any_source"],
        "GET",
        NETWORK,
        None,
    ),
    (
        [
            "TestGetLogLevelEndpoint.test_get_returns_expected_payload_shape",
            "TestGetLogLevelEndpoint.test_get_does_not_require_payload",
        ],
        "GET",
        LOOPBACK,
        None,
    ),
    (
        [
            "TestPostLogLevelEndpoint.test_post_with_valid_level_from_loopback_returns_200"
        ],
        "POST",
        LOOPBACK,
        {"level": "ERROR"},
    ),
    (
        [
            "TestPostLogLevelEndpoint.test_post_from_non_loopback_returns_403",
            "TestSourceLevelRegressions.test_post_endpoint_has_loopback_check",
        ],
        "POST",
        NETWORK,
        {"level": "DEBUG"},
    ),
    (
        ["TestPostLogLevelEndpoint.test_post_missing_level_returns_400"],
        "POST",
        LOOPBACK,
        {},
    ),
    (
        ["TestPostLogLevelEndpoint.test_post_non_string_level_returns_400"],
        "POST",
        LOOPBACK,
        {"level": 123},
    ),
    (
        [
            "TestPostLogLevelEndpoint.test_post_invalid_level_enum_returns_400_with_valid_hint"
        ],
        "POST",
        LOOPBACK,
        {"level": "VERBOSE"},
    ),
]


def root_level_name() -> str:
    return logging.getLevelName(logging.getLogger().getEffectiveLevel())


def start_at_warning() -> None:
    el._apply_log_level(logging.WARNING)


def run(ops: list[dict[str, Any]]) -> list[Any]:
    start_at_warning()
    out: list[Any] = []
    with mock.patch.object(el.enhanced_logger, "info", lambda *a, **k: None):
        for op in ops:
            if "set" in op:
                try:
                    out.append({"ok": el.apply_runtime_log_level(op["set"])})
                except ValueError as exc:
                    out.append({"error": str(exc)})
            else:
                out.append(el.get_current_log_level())
    start_at_warning()
    return out


def helper_rows() -> list[dict[str, Any]]:
    return [{"tests": tests, "ops": ops, "out": run(ops)} for tests, ops in HELPER]


def call(
    ui: Any, method: str, peer: str, body: Any, patched_visitor: str | None
) -> tuple[int, Any, str]:
    """One call of the route. `patched_visitor` is the way of the Python test, `peer` is the real one."""
    start_at_warning()
    kwargs: dict[str, Any] = {}
    if patched_visitor is None:
        kwargs["environ_overrides"] = {"REMOTE_ADDR": peer}
    if body is not None:
        kwargs["json"] = body
    with contextlib.ExitStack() as stack:
        stack.enter_context(
            mock.patch.object(el.enhanced_logger, "info", lambda *a, **k: None)
        )
        if patched_visitor is not None:
            stack.enter_context(
                mock.patch.object(
                    system_module, "_get_client_ip", return_value=patched_visitor
                )
            )
        response = ui.app.test_client().open(PATH, method=method, **kwargs)
    status, answer = response.status_code, response.get_json()
    after = root_level_name()
    start_at_warning()
    return status, answer, after


def route_rows() -> list[dict[str, Any]]:
    ui = WebFeedbackUI(prompt="log-level route test", task_id="ll-rt", port=0)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    out = []
    for tests, method, peer, body in ROUTES:
        status, answer, after = call(ui, method, peer, body, None)
        if peer == NETWORK:
            # The way of the Python test: the connection is local, the visitor is patched.
            patched = call(ui, method, peer, body, NETWORK)
            assert patched == (status, answer, after), (patched, status, answer)
        out.append(
            {
                "tests": tests,
                "method": method,
                "peer": peer,
                "body": body,
                "status": status,
                "answer": answer,
                "root_after": after,
            }
        )
    return out


def main() -> None:
    start_at_warning()
    data = {
        "valid_levels": list(el.VALID_LOG_LEVELS),
        "helper": helper_rows(),
        "routes": route_rows(),
    }
    write_vectors("gap_system_log_level", data)
    print(f"{len(data['helper'])} helper runs, {len(data['routes'])} route calls")


if __name__ == "__main__":
    main()
