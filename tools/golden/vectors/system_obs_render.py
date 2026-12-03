"""Record the whole text of `GET /api/system/metrics` for scripted sources.

`_render_prometheus_metrics` reads ten places: the process clock, the version, the build, the
event bus, the token age, the task queue, the log ring, the notifier twice, and the MCP counters.
The recorder replaces each with a fake that returns what the case says, runs the real
renderer, and keeps the text. Where the real helper does work of its own on the way (the
notification summary, which turns `get_status()` into figures), the fake sits under it and the
real helper runs.

A case with a source set to `null` has a source that is missing or fails, and the text shows a
gap where its families would be. The Rust test builds the same sources, with the same helper, and
compares the text byte for byte.
"""

from __future__ import annotations

import random
from types import SimpleNamespace
from typing import Any

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import (  # noqa: E402
    enhanced_logging,
    mcp_tool_call_metrics,
    task_queue_singleton,
)
from ai_intervention_agent import notification_manager as notification_module  # noqa: E402
from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402
from ai_intervention_agent.web_ui_routes import task as task_routes  # noqa: E402

INF = float("inf")
TOOL_BOUNDS = list(mcp_tool_call_metrics._DEFAULT_LATENCY_BUCKETS)
NOTIFY_BOUNDS = [0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
PROVIDERS = ["bark", "web", "sound", "system"]
EVENT_TYPES = [
    "task_changed",
    "feedback_submitted",
    "log_level_changed",
    "heartbeat",
    "a",
    "z",
    "B",
    "x y",
    'q"uote',
    "back\\slash",
    "new\nline",
    "\u4e2d\u6587",
    "",
]
TOOLS = [
    "interactive_feedback",
    "nope",
    "\u5de5\u5177",
    "",
    "a b",
    'q"t',
    "n\nl",
    "back\\slash",
    "z_last",
]
ERRORS = [
    None,
    "",
    "provider_not_registered",
    "{'status_code': 502, 'detail': 'x'}",
    "TimeoutError: timed out",
    "boom",
]


def enc_float(x: float) -> str:
    if x != x:
        return "nan"
    if x == INF:
        return "inf"
    if x == -INF:
        return "-inf"
    return repr(x)


def maybe(rng: random.Random, value: Any, chance: float = 0.85) -> Any:
    return value if rng.random() < chance else None


def small_float(rng: random.Random) -> float:
    return rng.choice(
        [
            0.0,
            1.0,
            0.5,
            0.1 + 0.2,
            1e-05,
            1e-07,
            100.0,
            123.456,
            round(rng.uniform(0, 1), rng.randint(1, 8)),
            round(rng.uniform(0, 5000), rng.randint(0, 6)),
            rng.uniform(0, 1) * 10 ** rng.randint(-9, 12),
        ]
    )


def counter(rng: random.Random) -> int:
    return rng.choice([0, 1, 5, 42, rng.randint(0, 10**6), rng.randint(0, 2**40)])


def sse_snapshot(rng: random.Random) -> dict[str, Any]:
    kinds = rng.sample(EVENT_TYPES, rng.choice([0, 1, 1, 2, 3, 5, 8]))
    return {
        "emit_total": counter(rng),
        "latest_event_id": counter(rng),
        "gap_warnings_emitted": counter(rng),
        "backpressure_discards": counter(rng),
        "subscriber_count": rng.randint(0, 40),
        "history_size": rng.randint(0, 128),
        "heartbeat_total": counter(rng),
        "oversize_drops": counter(rng),
        "emit_by_type": {kind: counter(rng) for kind in kinds},
        "latency_ms": {
            "p50_ms": maybe(rng, small_float(rng), 0.7),
            "p95_ms": maybe(rng, small_float(rng), 0.7),
            "count": rng.randint(0, 512),
        },
        "schema_validate_mode": rng.choice(["off", "off", "warn", "strict"]),
        "schema_violation_total": counter(rng),
    }


def provider_stats(rng: random.Random) -> Any:
    roll = rng.random()
    if roll < 0.08:
        return None
    if roll < 0.12:
        return ["not", "a", "dict"]
    attempts = counter(rng)
    stats: dict[str, Any] = {
        "attempts": attempts,
        "success": rng.randint(0, attempts) if attempts < 10**7 else attempts,
        "failure": rng.randint(0, 50),
        "success_rate": maybe(rng, round(rng.uniform(0, 1), rng.randint(1, 6)), 0.8),
        "avg_latency_ms": maybe(rng, small_float(rng), 0.8),
        "last_success_at": maybe(rng, 1_700_000_000 + rng.random() * 1000, 0.6),
        "last_failure_at": maybe(rng, 1_700_000_000 + rng.random() * 1000, 0.6),
        "last_error": rng.choice(ERRORS),
        "success_streak": rng.randint(0, 20),
        "failure_streak": rng.randint(0, 20),
    }
    if rng.random() < 0.15:
        del stats[rng.choice(list(stats))]
    return stats


def notification_status(rng: random.Random) -> Any:
    """What `get_status()` returns, now and then with a field missing or of another type."""
    if rng.random() < 0.08:
        return None
    stats: Any
    roll = rng.random()
    if roll < 0.06:
        stats = None
    else:
        providers = {
            name: provider_stats(rng)
            for name in rng.sample(PROVIDERS, rng.choice([0, 1, 2, 3, 4, 4]))
        }
        stats = {
            "delivery_success_rate": maybe(rng, round(rng.uniform(0, 1), 4), 0.75),
            "events_finalized": counter(rng),
            "events_in_flight": rng.randint(0, 9),
            "providers": providers if rng.random() < 0.92 else None,
        }
        if rng.random() < 0.1:
            del stats[rng.choice(list(stats))]
    status: dict[str, Any] = {
        "enabled": rng.random() < 0.7,
        "providers": rng.sample(PROVIDERS, rng.randint(0, 4)),
        "queue_size": rng.choice([0, 1, 7, 250]),
        "stats": stats,
    }
    if rng.random() < 0.1:
        status["enabled"] = rng.choice([0, 1, "yes", "", None, 2.5])
    return status


def notification_latencies(rng: random.Random) -> list[list[Any]]:
    """`[provider, {count, sum_seconds, buckets}]` in the order of the dict."""
    rows: list[list[Any]] = []
    for name in rng.sample(PROVIDERS, rng.choice([0, 1, 2, 4])):
        count = rng.choice([0, 1, 9, rng.randint(0, 5000)])
        total = 0
        buckets: list[list[Any]] = []
        for bound in NOTIFY_BOUNDS:
            total = min(count, total + rng.randint(0, max(1, count // 3)))
            buckets.append([enc_float(bound), total])
        buckets.append(["inf", count])
        rows.append(
            [
                name,
                {
                    "count": count,
                    "sum_seconds": small_float(rng),
                    "buckets": buckets,
                },
            ]
        )
    return rows


def tool_figures(rng: random.Random) -> tuple[list[list[Any]], list[list[Any]]]:
    names = rng.sample(TOOLS, rng.choice([0, 1, 2, 4]))
    stats = []
    latency = []
    for tool in names:
        success, failure = counter(rng), counter(rng)
        stats.append(
            [tool, {"success": success, "failure": failure, "total": success + failure}]
        )
        for status in rng.sample(["success", "failure"], rng.choice([0, 1, 2, 2])):
            count = rng.choice([0, 1, 9, rng.randint(0, 5000)])
            total = 0
            buckets: list[list[Any]] = []
            for bound in TOOL_BOUNDS:
                total = min(count, total + rng.randint(0, max(1, count // 3)))
                buckets.append([enc_float(bound), total])
            buckets.append(["inf", count])
            latency.append(
                [
                    tool,
                    status,
                    {
                        "count": count,
                        "sum_seconds": small_float(rng),
                        "buckets": buckets,
                    },
                ]
            )
    return stats, latency


def build_case(rng: random.Random, pool: list[str]) -> dict[str, Any]:
    stats, latency = tool_figures(rng)
    build = maybe(
        rng,
        {
            "git_commit": rng.choice(["unknown", "4e1ee09", "", 'q"x', "a\nb"]),
            "git_branch": rng.choice(
                ["unknown", "main", "rust-rewrite-system-obs", "\u5206\u652f"]
            ),
            "git_dirty": rng.choice(["unknown", "yes", "no"]),
        },
        0.8,
    )
    return {
        "uptime": maybe(rng, round(rng.uniform(0, 10**7), 3), 0.85),
        "version": rng.choice(["1.9.2", "1.9.2", "", None, 'v"1"', rng.choice(pool)]),
        "build": build,
        "sse": maybe(rng, sse_snapshot(rng), 0.85),
        "token_age": maybe(rng, rng.randint(0, 10**8), 0.5),
        "task_queue": maybe(
            rng,
            {"total": rng.randint(0, 40), "max_tasks": rng.choice([10, 50, 100])},
            0.85,
        ),
        "recent_errors": maybe(rng, rng.randint(0, 30), 0.85),
        "notification": notification_status(rng),
        "notification_latency": notification_latencies(rng),
        "tool_stats": stats,
        "tool_latency": latency,
    }


class FakeBus:
    def __init__(self, snapshot: dict[str, Any] | None) -> None:
        self.snapshot = snapshot

    def stats_snapshot(self) -> dict[str, Any]:
        if self.snapshot is None:
            raise RuntimeError("the bus is gone")
        return self.snapshot


class FakeQueue:
    def __init__(self, figures: dict[str, int] | None) -> None:
        self.figures = figures

    @property
    def max_tasks(self) -> int:
        if self.figures is None:
            raise RuntimeError("no queue")
        return self.figures["max_tasks"]

    def get_task_count(self) -> dict[str, int]:
        if self.figures is None:
            raise RuntimeError("no queue")
        return {"total": self.figures["total"]}


def float_of(text: str) -> float:
    return float(text)


def histogram_state(state: dict[str, Any]) -> dict[str, Any]:
    return {
        "count": state["count"],
        "sum_seconds": state["sum_seconds"],
        "buckets": {float_of(bound): value for bound, value in state["buckets"]},
    }


MISSING = object()


def render(case: dict[str, Any]) -> str:
    """Install the fakes for one case, run the renderer, and put the real functions back."""
    notifier = notification_module.notification_manager
    status = case["notification"]
    latencies = {
        name: histogram_state(state) for name, state in case["notification_latency"]
    }
    tool_stats = {tool: dict(counts) for tool, counts in case["tool_stats"]}
    tool_latency = {
        (tool, status_name): histogram_state(state)
        for tool, status_name, state in case["tool_latency"]
    }
    mcp = SimpleNamespace(
        get_mcp_tool_call_stats=lambda: tool_stats,
        get_mcp_tool_call_latency_snapshot=lambda: tool_latency,
    )
    recent_errors = case["recent_errors"]

    def fail_errors(_cutoff: float) -> tuple[int, int]:
        raise RuntimeError("no ring")

    patches: list[tuple[Any, str, Any]] = [
        (S, "_safe_uptime_seconds", lambda: case["uptime"]),
        (S, "_safe_project_version", lambda: case["version"]),
        (S, "_safe_build_info", lambda: case["build"]),
        (S, "_safe_token_age_seconds", lambda: case["token_age"]),
        (S, "_get_mcp_tool_call_metrics_module", lambda: mcp),
        (task_routes, "_sse_bus", FakeBus(case["sse"])),
        (task_queue_singleton, "get_task_queue", lambda: FakeQueue(case["task_queue"])),
        (
            enhanced_logging,
            "get_recent_error_stats",
            fail_errors
            if recent_errors is None
            else lambda _cutoff: (recent_errors, 99),
        ),
        (notifier, "get_status", lambda: status),
        (notifier, "get_provider_latency_histograms_snapshot", lambda: latencies),
    ]
    saved = [
        (target, name, vars(target).get(name, MISSING)) for target, name, _ in patches
    ]
    try:
        for target, name, value in patches:
            setattr(target, name, value)
        return S._render_prometheus_metrics()
    finally:
        for target, name, old in saved:
            if old is MISSING:
                delattr(target, name)
            else:
                setattr(target, name, old)


def empty_case() -> dict[str, Any]:
    return {
        "uptime": None,
        "version": None,
        "build": None,
        "sse": None,
        "token_age": None,
        "task_queue": None,
        "recent_errors": None,
        "notification": None,
        "notification_latency": [],
        "tool_stats": [],
        "tool_latency": [],
    }


def main() -> None:
    rng = random.Random(14006)
    pool = tricky_strings(14007, 40, 10)
    cases = [empty_case()]
    cases += [build_case(rng, pool) for _ in range(160)]
    for case in cases:
        case["out"] = render(case)
    write_vectors("system_obs_render", {"cases": cases})


if __name__ == "__main__":
    main()
