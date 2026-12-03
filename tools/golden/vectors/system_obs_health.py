"""Record the answers of `GET /api/system/health` for scripted sources.

The route reads the event bus, the task queue, the log ring and the notifier, adds the facts
about this computer, and turns the four checks into one status word and one HTTP status. The
recorder runs the real view in a real `WebFeedbackUI` through the test client, with a fake behind
each source, and keeps the status code and the exact text of the body. The text carries the key
order, the number formats and the `null`s.

The cases cover:

* the three words (`healthy`, `degraded`, `unhealthy`) and every cause of the last two: a
  failing check, a dropped subscriber, an error line in the ring, and a notifier that delivers
  under 80 percent after 30 events;
* a visitor who may see the facts about this computer and one who may not;
* a notifier status with fields of the wrong type, which Python handles by duck typing: counts
  that are text, floats, booleans, lists, and a `last_error` that is not a string;
* `now` with a fraction, and event times at all distances from it, for the rounding of ages.
"""

from __future__ import annotations

import random
from types import SimpleNamespace
from typing import Any

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import (  # noqa: E402
    enhanced_logging,
    task_queue_singleton,
)
from ai_intervention_agent import notification_manager as notification_module  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402
from ai_intervention_agent.web_ui_routes import task as task_routes  # noqa: E402

PROVIDERS = ["bark", "web", "sound", "system"]
ERRORS: list[Any] = [
    None,
    "",
    "provider_not_registered",
    "{'status_code': 502, 'detail': 'x'}",
    "TimeoutError: timed out",
    "ConnectError: connection refused",
    "404 not found",
    "boom",
    5,
    0,
    False,
    True,
    1.5,
    {"status_code": 503},
    {"a": [1, 2]},
    ["timeout"],
    [],
    {},
]
HOSTS = {
    "version": ["1.9.2", None, "", "1.0\u00e9"],
    "config_file_path": [
        None,
        "/home/user/.config/ai-intervention-agent/config.toml",
        "/tmp/\u4e2d\u6587/config.toml",
        'C:\\Users\\x "y"\\config.toml',
    ],
}
MESSAGES = [
    "boom",
    "",
    "no such thing",
    "\u4e2d\u6587 error",
    'quote " and \\ slash',
    "line\nbreak",
]


def random_now(rng: random.Random) -> float:
    return 1_700_000_000 + round(rng.random() * 1_000_000, rng.choice([0, 1, 3, 6]))


def count_like(rng: random.Random, messy: bool) -> Any:
    """A field that should hold a count. A messy one may hold a value of another type.

    Some of those convert (`"12"`, `2.9`, `True`) and some make `int()` raise, which turns the
    whole notification check into a failure.
    """
    if not messy or rng.random() < 0.35:
        return rng.choice([0, 1, 2, 7, 30, 31, 500, rng.randint(0, 10**6), None])
    roll = rng.random()
    if roll < 0.18:
        return rng.choice([0.0, 2.9, -2.9, 7.0, 1e10, 123456.789, 0.5])
    if roll < 0.4:
        return rng.choice(["12", " 7 ", "1_0", "+3", "-4", "\u0663", "0", "007"])
    if roll < 0.5:
        return rng.choice(["abc", "1.5", "0x10", "1e3", "--1", "1__0", " "])
    if roll < 0.7:
        return rng.choice([True, False])
    if roll < 0.78:
        return rng.choice([[1], {"a": 1}, ["x", "y"]])
    return rng.choice(["", 0, 0.0, None, [], {}])


def number_like(rng: random.Random, messy: bool) -> Any:
    """A rate or a latency: a number. A messy one may hold another type."""
    roll = rng.random()
    if not messy or roll < 0.5:
        return rng.choice(
            [
                0.0,
                1.0,
                0.5,
                0.8,
                0.79,
                0.7999999999999999,
                0.85,
                round(rng.random(), rng.randint(1, 8)),
                round(rng.uniform(0, 3000), rng.randint(0, 6)),
                0,
                1,
                120,
            ]
        )
    if roll < 0.75:
        return None
    if roll < 0.85:
        return rng.choice([True, False])
    return rng.choice(["0.5", "x", "", [], {}, [0.5]])


def time_like(rng: random.Random, now: float, messy: bool) -> Any:
    """The time of an event, in seconds since the epoch. A messy one may hold another type."""
    roll = rng.random()
    if roll < (0.55 if messy else 0.85):
        return now - rng.choice(
            [
                0.0,
                0.004,
                0.005,
                0.015,
                0.125,
                0.375,
                1.005,
                2.675,
                59.999,
                3600.0,
                rng.random() * 100000,
                round(rng.random() * 1000, rng.randint(0, 7)),
            ]
        )
    if not messy:
        return None
    if roll < 0.62:
        return now + rng.choice([1.0, 100.5])
    if roll < 0.7:
        return rng.choice([0, 0.0, None, False])
    if roll < 0.78:
        return rng.choice([True, 1, 1.0, 1700000000, 1699999999.5])
    return rng.choice(["1700000000", "x", [], {}])


def provider_stats(rng: random.Random, now: float) -> Any:
    if rng.random() < 0.05:
        return rng.choice([None, [], "text", 5, True])
    messy = rng.random() < 0.3
    stats: dict[str, Any] = {
        "attempts": count_like(rng, messy),
        "success": count_like(rng, messy),
        "failure": count_like(rng, messy),
        "success_rate": number_like(rng, messy),
        "avg_latency_ms": number_like(rng, messy),
        "last_success_at": time_like(rng, now, messy),
        "last_failure_at": time_like(rng, now, messy),
        "last_error": rng.choice(ERRORS),
        "success_streak": count_like(rng, messy),
        "failure_streak": count_like(rng, messy),
    }
    if rng.random() < 0.15:
        del stats[rng.choice(list(stats))]
    if rng.random() < 0.3:
        stats["last_error"] = rng.choice(
            tricky_strings(rng.randint(0, 10**6), 3, 12) + ERRORS
        )
    return stats


def healthy_stats(rng: random.Random) -> dict[str, Any]:
    """A status that a working notifier reports, so that the other causes can be tried alone."""
    return {
        "enabled": rng.random() < 0.7,
        "providers": ["web", "sound"],
        "queue_size": rng.choice([0, 1, 3]),
        "stats": {
            "delivery_success_rate": rng.choice([None, 1.0, 0.95, 0.9]),
            "events_finalized": rng.choice([0, 5, 29, 30, 100]),
            "events_in_flight": rng.choice([0, 1, 2]),
            "providers": {
                "web": {"attempts": 3, "success": 3, "failure": 0, "success_rate": 1.0},
            },
        },
    }


def notification_status(rng: random.Random, now: float) -> Any:
    roll = rng.random()
    if roll < 0.06:
        return rng.choice([None, [], "text", 5])
    if roll < 0.45:
        return healthy_stats(rng)
    stats: Any
    messy = rng.random() < 0.3
    if rng.random() < 0.05:
        stats = rng.choice([None, [], "text", 7])
    else:
        providers: Any = {
            name: provider_stats(rng, now)
            for name in rng.sample(PROVIDERS, rng.choice([0, 1, 2, 3, 4, 4]))
        }
        if rng.random() < 0.05:
            providers = rng.choice([None, [], "p", 3])
        stats = {
            "delivery_success_rate": number_like(rng, messy),
            "events_finalized": count_like(rng, messy),
            "events_in_flight": count_like(rng, messy),
            "providers": providers,
        }
        if rng.random() < 0.1:
            del stats[rng.choice(list(stats))]
    status: dict[str, Any] = {
        "enabled": rng.choice([True, True, False, 0, 1, "", "yes", None, [], [0], 2.5]),
        "providers": rng.choice(
            [["web", "sound"], [], ["a"], "text", None, 3, ["a", "b", "c", "d"]]
        ),
        "queue_size": count_like(rng, messy),
        "stats": stats,
    }
    if rng.random() < 0.1:
        del status[rng.choice(list(status))]
    return status


def sse_check(rng: random.Random) -> dict[str, Any]:
    """A snapshot or the message of a failure."""
    if rng.random() < 0.12:
        return {"error": rng.choice(MESSAGES)}
    return {
        "snapshot": {
            "subscriber_count": rng.randint(0, 20),
            "backpressure_discards": rng.choice([0, 0, 0, 1, 5, 10**6]),
            "gap_warnings_emitted": rng.choice([0, 0, 2, 40]),
        }
    }


def task_check(rng: random.Random) -> dict[str, Any]:
    if rng.random() < 0.1:
        return {"error": rng.choice(MESSAGES)}
    return {
        "figures": {"total": rng.randint(0, 30), "max_tasks": rng.choice([10, 50, 100])}
    }


def errors_check(rng: random.Random) -> dict[str, Any]:
    if rng.random() < 0.1:
        return {"error": rng.choice(MESSAGES)}
    return {"count": rng.choice([0, 0, 0, 1, 3, 50]), "total": rng.randint(0, 200)}


def host_facts(rng: random.Random) -> dict[str, Any]:
    overrides: Any = rng.choice(
        [
            None,
            {},
            {"AI_INTERVENTION_AGENT_WEB_UI_PORT": "9000"},
            {
                "AI_INTERVENTION_AGENT_WEB_UI_HOST": "0.0.0.0",
                "AI_INTERVENTION_AGENT_WEB_UI_PORT": "80",
                "AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE": "zh-CN",
            },
            {"AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE": "\u4e2d\u6587 \u00e9"},
        ]
    )
    build: Any = rng.choice(
        [
            None,
            {"git_commit": "unknown", "git_branch": "unknown", "git_dirty": "unknown"},
            {"git_commit": "4e1ee09", "git_branch": "main", "git_dirty": "yes"},
            {"git_commit": 'a"b', "git_branch": "\u5206\u652f", "git_dirty": "no"},
        ]
    )
    return {
        "version": rng.choice(HOSTS["version"]),
        "uptime": rng.choice(
            [
                None,
                0.0,
                12.345,
                1e-05,
                86400.0,
                123456789.012,
                round(rng.uniform(0, 1e7), 3),
            ]
        ),
        "config_file_path": rng.choice(HOSTS["config_file_path"]),
        "env_overrides": overrides,
        "build": build,
    }


class FakeBus:
    def __init__(self, check: dict[str, Any]) -> None:
        self.check = check

    def stats_snapshot(self) -> dict[str, Any]:
        if "error" in self.check:
            raise RuntimeError(self.check["error"])
        return dict(self.check["snapshot"])


class FakeQueue:
    def __init__(self, check: dict[str, Any]) -> None:
        self.check = check

    @property
    def max_tasks(self) -> int:
        return self.check["figures"]["max_tasks"]

    def get_task_count(self) -> dict[str, int]:
        if "error" in self.check:
            raise RuntimeError(self.check["error"])
        return {"total": self.check["figures"]["total"]}


MISSING = object()


def ask(client: Any, case: dict[str, Any]) -> tuple[int, str]:
    notifier = notification_module.notification_manager
    status = case["notification"]
    now = case["now"]
    host = case["host"]
    errors = case["recent_errors"]

    def recent_errors(_cutoff: float) -> tuple[int, int]:
        if "error" in errors:
            raise RuntimeError(errors["error"])
        return errors["count"], errors["total"]

    patches: list[tuple[Any, str, Any]] = [
        (S, "time", SimpleNamespace(time=lambda: now)),
        (S, "_is_authorized", lambda: case["authorized"]),
        (S, "_safe_project_version", lambda: host["version"]),
        (S, "_safe_uptime_seconds", lambda: host["uptime"]),
        (S, "_safe_config_file_path", lambda: host["config_file_path"]),
        (S, "_safe_web_ui_env_overrides", lambda: host["env_overrides"]),
        (S, "_safe_build_info", lambda: host["build"]),
        (task_routes, "_sse_bus", FakeBus(case["sse"])),
        (task_queue_singleton, "get_task_queue", lambda: FakeQueue(case["task_queue"])),
        (enhanced_logging, "get_recent_error_stats", recent_errors),
        (notifier, "get_status", lambda: status),
    ]
    saved = [
        (target, name, vars(target).get(name, MISSING)) for target, name, _ in patches
    ]
    try:
        for target, name, value in patches:
            setattr(target, name, value)
        response = client.get(
            "/api/system/health", environ_overrides={"REMOTE_ADDR": "127.0.0.1"}
        )
        return response.status_code, response.get_data(as_text=True)
    finally:
        for target, name, old in saved:
            if old is MISSING:
                delattr(target, name)
            else:
                setattr(target, name, old)


def build_case(rng: random.Random) -> dict[str, Any]:
    now = random_now(rng)
    return {
        "now": now,
        "authorized": rng.random() < 0.6,
        "sse": sse_check(rng),
        "task_queue": task_check(rng),
        "recent_errors": errors_check(rng),
        "notification": notification_status(rng, now),
        "host": host_facts(rng),
    }


def main() -> None:
    ui = WebFeedbackUI(prompt="", predefined_options=[], host="127.0.0.1", port=8081)
    setattr(ui.limiter, "enabled", False)  # noqa: B010
    client = ui.app.test_client()
    rng = random.Random(14008)
    cases = [build_case(rng) for _ in range(1200)]
    for case in cases:
        code, text = ask(client, case)
        case["status_code"] = code
        case["out"] = text
    write_vectors("system_obs_health", {"cases": cases})


if __name__ == "__main__":
    main()
