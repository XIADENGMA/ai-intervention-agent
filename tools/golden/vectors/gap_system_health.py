"""Record the literal values of the health tests r121, r132, r142, r143 and r53f.

The recorders of the observability slice draw their inputs at random. The Python tests use fixed
values, and a fixed value is not sure to be among the drawn ones. This recorder runs the real
helpers and the real view with the values of the tests and keeps what Python answered.

- `classify`: `_classify_last_error` for every text of r142 and r143.
- `snapshots`: `_safe_per_provider_snapshot` for every table of statistics of r142 and r143.
- `summaries`: `_safe_notification_summary` for the statuses of r121 and r142.
- `health`: the answer of `GET /api/system/health` (code and text) for scripted sources, with the
  edges that the random recorder leaves out: the line of 30 events and a success rate of 0.8,
  each failing check alone, and a build that says `unknown`.
"""

from __future__ import annotations

import copy
from typing import Any
from unittest import mock

from _util import isolate_config, write_vectors

isolate_config()

from system_obs_health import ask  # noqa: E402

from ai_intervention_agent import notification_manager as notification_module  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402

NOW = 1_700_000_000.5
SOON = 1_000.0

LEAKY = (
    "Bark API returned 401 for https://api.day.app/push?device_key=SECRET_KEY_123 "
    "with token=BARK_TOKEN_X"
)

# The texts that r142 and r143 hand to `_classify_last_error`.
ERRORS: list[str | None] = [
    None,
    "",
    "{'status_code': 401, 'detail': 'Bark API returned 401'}",
    "{'status_code': 403, 'detail': 'Forbidden'}",
    "{'status_code': 404, 'detail': 'Not Found'}",
    "{'status_code': 500, 'detail': 'Internal'}",
    "{'status_code': 503, 'detail': 'Bad Gateway'}",
    "HTTP 401 Unauthorized: Bark device key invalid",
    "500 Internal Server Error from upstream",
    "provider_not_registered",
    "Provider_Not_Registered",
    "Connection timeout",
    "Request timed out after 30 seconds",
    "httpx.TimeoutException: read timeout",
    "Connection refused on port 443",
    "DNS lookup failed for api.day.app",
    "Name resolution error: ENOTFOUND",
    "Network unreachable",
    "ConnectionError(); ConnectError",
    "{'status_code': 504, 'detail': 'Gateway timeout'}",
    "{'status_code': 401, 'detail': 'Connection refused: invalid auth'}",
    "Some unstructured error msg",
    "oops",
    "{'status_code': 401, 'detail': 'Bark API failed: device_key=SECRET_KEY_DO_NOT_LEAK'}",
    "{'status_code': 500, 'detail': 'POST https://api.day.app/SOMETOKEN/push'}",
    "BARK_TOKEN_LEAKED HTTP 403 Forbidden",
    LEAKY,
    "Connection refused",
    "{'status_code': 500}",
    "Random error",
    "Read timed out",
    "DNS resolution failed",
    "{'status_code': 401, 'detail': 'X'}",
    "{'status_code': 401, 'detail': '...'}",
]

# The seven texts of `test_class_value_in_constant_set`.
CLASS_CASES = [
    "Connection refused",
    "{'status_code': 500}",
    "Random error",
    "provider_not_registered",
    "Read timed out",
    "DNS resolution failed",
    "{'status_code': 401, 'detail': 'X'}",
]


def stats(
    *,
    attempts: int = 0,
    success: int = 0,
    failure: int = 0,
    success_rate: float | None = None,
    avg_latency_ms: float | None = None,
    last_success_at: float | None = None,
    last_failure_at: float | None = None,
    last_error: str | None = None,
) -> dict[str, Any]:
    """The table of one channel, as r142 builds it."""
    return {
        "attempts": attempts,
        "success": success,
        "failure": failure,
        "success_rate": success_rate,
        "avg_latency_ms": avg_latency_ms,
        "last_success_at": last_success_at,
        "last_failure_at": last_failure_at,
        "last_error": last_error,
    }


def snapshot_cases() -> list[tuple[str, dict[str, Any], float]]:
    """A name, the channels of the statistics and the time that ages are counted from."""
    cases: list[tuple[str, dict[str, Any], float]] = [
        ("empty", {}, NOW),
        ("only bark", {"bark": stats(attempts=10, success=8, success_rate=0.8)}, NOW),
        ("unknown channel", {"unknown": stats(attempts=1)}, NOW),
        ("all keys", {"bark": stats(attempts=1, success=1)}, NOW),
        (
            "no internal field leaks",
            {
                "bark": stats(
                    attempts=10, success=8, success_rate=0.8, last_success_at=NOW - 10
                )
            },
            NOW,
        ),
        ("zero attempts", {"bark": stats(attempts=0, success_rate=None)}, NOW),
        (
            "rate passes through",
            {"bark": stats(attempts=20, success=15, failure=5, success_rate=0.75)},
            NOW,
        ),
        ("no latency", {"web": stats(attempts=0, avg_latency_ms=None)}, NOW),
        (
            "latency passes through",
            {"web": stats(attempts=10, avg_latency_ms=234.56)},
            NOW,
        ),
        (
            "recent success",
            {"bark": stats(attempts=1, last_success_at=1_000_000.0 - 5)},
            1_000_000.0,
        ),
        (
            "old success",
            {"bark": stats(attempts=1, last_success_at=1_000_000.0 - 3600)},
            1_000_000.0,
        ),
        (
            "success in the future",
            {"bark": stats(attempts=1, last_success_at=SOON + 50)},
            SOON,
        ),
        ("no last success", {"bark": stats(attempts=0, last_success_at=None)}, NOW),
        (
            "two ages",
            {
                "bark": stats(
                    attempts=10,
                    success=5,
                    failure=5,
                    last_success_at=SOON - 10,
                    last_failure_at=SOON - 100,
                )
            },
            SOON,
        ),
        (
            "last error is not shown",
            {"bark": stats(attempts=1, failure=1, last_error=LEAKY)},
            NOW,
        ),
        (
            "no last error",
            {"bark": stats(attempts=1, success=1, last_error=None)},
            NOW,
        ),
        (
            "empty last error",
            {"bark": stats(attempts=1, success=1, last_error="")},
            NOW,
        ),
        ("stats that is not a table", {"bark": "corrupted"}, NOW),
        ("table with no fields", {"bark": {}}, NOW),
        (
            "failure with a 401",
            {
                "bark": {
                    "attempts": 1,
                    "success": 0,
                    "failure": 1,
                    "success_rate": 0.0,
                    "avg_latency_ms": None,
                    "last_success_at": None,
                    "last_failure_at": NOW,
                    "last_error": "{'status_code': 401, 'detail': '...'}",
                }
            },
            NOW,
        ),
        (
            "success with no error",
            {
                "bark": {
                    "attempts": 1,
                    "success": 1,
                    "failure": 0,
                    "success_rate": 1.0,
                    "avg_latency_ms": 100,
                    "last_success_at": NOW,
                    "last_failure_at": None,
                    "last_error": None,
                }
            },
            NOW,
        ),
        (
            "fields missing",
            {
                "bark": {
                    "attempts": 1,
                    "success": 0,
                    "failure": 1,
                    "success_rate": 0.0,
                    "last_failure_at": NOW,
                    "last_error": "Connection refused",
                }
            },
            NOW,
        ),
    ]
    for text in CLASS_CASES:
        cases.append(
            (
                f"class of {text!r}",
                {"bark": {"attempts": 1, "failure": 1, "last_error": text}},
                NOW,
            )
        )
    return cases


def summary_statuses() -> list[tuple[str, Any, float]]:
    providers_stats = {
        "bark": {
            "attempts": 1,
            "success": 1,
            "failure": 0,
            "last_success_at": 1230.0,
        }
    }
    return [
        ("missing collections", {"enabled": True, "queue_size": 2}, 1234.5),
        (
            "supplied now",
            {
                "enabled": True,
                "providers": ["bark"],
                "queue_size": 0,
                "stats": {
                    "delivery_success_rate": 1.0,
                    "events_finalized": 1,
                    "events_in_flight": 0,
                    "providers": providers_stats,
                },
            },
            1234.5,
        ),
        ("not a table", "not a dict", NOW),
        (
            "bark with empty channels",
            {
                "enabled": True,
                "providers": ["bark"],
                "queue_size": 0,
                "stats": {
                    "delivery_success_rate": 1.0,
                    "events_finalized": 1,
                    "events_in_flight": 0,
                    "providers": {},
                },
            },
            NOW,
        ),
        (
            "channels that are not a table",
            {
                "enabled": True,
                "providers": [],
                "queue_size": 0,
                "stats": {
                    "delivery_success_rate": None,
                    "events_finalized": 0,
                    "events_in_flight": 0,
                    "providers": "this is not a dict",
                },
            },
            NOW,
        ),
    ]


def sse(subscribers: int = 0, discards: int = 0, gaps: int = 0) -> dict[str, Any]:
    return {
        "snapshot": {
            "subscriber_count": subscribers,
            "backpressure_discards": discards,
            "gap_warnings_emitted": gaps,
        }
    }


def queue(total: int = 0, max_tasks: int = 10) -> dict[str, Any]:
    return {"figures": {"total": total, "max_tasks": max_tasks}}


def errors(count: int = 0, total: int = 0) -> dict[str, Any]:
    return {"count": count, "total": total}


def notifier(
    finalized: int = 1, rate: float | None = 1.0, in_flight: int = 0
) -> dict[str, Any]:
    return {
        "enabled": True,
        "providers": ["web", "sound"],
        "queue_size": 0,
        "stats": {
            "delivery_success_rate": rate,
            "events_finalized": finalized,
            "events_in_flight": in_flight,
            "providers": {
                "web": {"attempts": 3, "success": 3, "failure": 0, "success_rate": 1.0}
            },
        },
    }


HOST: dict[str, Any] = {
    "version": "1.9.2",
    "uptime": 30.123,
    "config_file_path": "/tmp/aiia/config.toml",
    "env_overrides": {"AI_INTERVENTION_AGENT_WEB_UI_PORT": "8081"},
    "build": {"git_commit": "4e1ee09", "git_branch": "main", "git_dirty": "no"},
}
UNKNOWN_BUILD = {
    "git_commit": "unknown",
    "git_branch": "unknown",
    "git_dirty": "unknown",
}


def health_case(note: str, **parts: Any) -> dict[str, Any]:
    case: dict[str, Any] = {
        "note": note,
        "now": NOW,
        "authorized": True,
        "sse": sse(),
        "task_queue": queue(),
        "recent_errors": errors(),
        "notification": notifier(),
        "host": copy.deepcopy(HOST),
    }
    case.update(parts)
    return case


def health_cases() -> list[dict[str, Any]]:
    cases = [
        health_case("all checks pass, local visitor"),
        health_case("all checks pass, stranger", authorized=False),
        health_case("one error line in five minutes", recent_errors=errors(1, 1)),
        health_case("old errors only", recent_errors=errors(0, 5)),
        health_case("dropped subscriber", sse=sse(2, 1, 0)),
        health_case("gap warnings only", sse=sse(2, 0, 3)),
        health_case("bus fails", sse={"error": "sse bus crashed"}),
        health_case("queue fails", task_queue={"error": "queue crashed"}),
        health_case("error ring fails", recent_errors={"error": "ring crashed"}),
        health_case("queue full", task_queue=queue(10, 10)),
        health_case("build says unknown", host={**HOST, "build": UNKNOWN_BUILD}),
        health_case(
            "no build, no version", host={**HOST, "build": None, "version": None}
        ),
        health_case("no uptime", host={**HOST, "uptime": None}),
        health_case("no config path", host={**HOST, "config_file_path": None}),
        health_case("notification status is not a table", notification="not a dict"),
    ]
    for finalized in (0, 29, 30, 31, 100):
        for rate in (None, 0.0, 0.79, 0.7999, 0.8, 0.81, 1.0):
            cases.append(
                health_case(
                    f"{finalized} events at rate {rate}",
                    notification=notifier(finalized, rate),
                )
            )
    return cases


def main() -> None:
    manager = notification_module.notification_manager

    classify = [{"in": text, "out": S._classify_last_error(text)} for text in ERRORS]

    snapshots = [
        {
            "note": note,
            "stats": table,
            "now": now,
            "out": S._safe_per_provider_snapshot(table, now),
        }
        for note, table, now in snapshot_cases()
    ]

    summaries = []
    for note, status, now in summary_statuses():
        with mock.patch.object(manager, "get_status", return_value=status):
            out = S._safe_notification_summary(now=now)
        summaries.append({"note": note, "status": status, "now": now, "out": out})

    ui = WebFeedbackUI(prompt="", predefined_options=[], host="127.0.0.1", port=8081)
    setattr(ui.limiter, "enabled", False)  # noqa: B010
    client = ui.app.test_client()
    health = []
    for case in health_cases():
        code, text = ask(client, case)
        health.append({**case, "status_code": code, "out": text})

    write_vectors(
        "gap_system_health",
        {
            "classify": classify,
            "snapshots": snapshots,
            "summaries": summaries,
            "health": health,
        },
    )


if __name__ == "__main__":
    main()
