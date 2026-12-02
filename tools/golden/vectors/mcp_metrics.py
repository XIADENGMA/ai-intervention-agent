"""Record the counters and the latency histograms of MCP tool calls.

`ToolCallCounterMiddleware` times each call with `time.monotonic`, counts it as a success or a
failure, and files the duration into one histogram per tool and status. A call that is cancelled
is neither. The recorder runs the real middleware with a scripted clock, so the durations are
exact, and it records what the two readers return after every step. The Rust port replays the
steps through `record_call`.

Durations are whole nanoseconds. The sums are recorded as whole nanoseconds too, so the replay
does not depend on how the last bit of a float sum rounds.
"""

from __future__ import annotations

import asyncio
import random
from types import SimpleNamespace
from typing import Any

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import mcp_tool_call_metrics as metrics  # noqa: E402

BOUNDS = metrics._DEFAULT_LATENCY_BUCKETS
SECOND = 10**9
TOOLS = ["interactive_feedback", "nope", "工具", "", "a b", "interactive_feedback "]


class Boom(Exception):
    """A tool that fails."""


def edge_durations() -> list[int]:
    """Whole nanoseconds on both sides of every bucket bound, and the ends of the range."""
    edges = [0, 1, 999, 10**6]
    for bound in BOUNDS:
        ns = round(bound * SECOND)
        edges += [ns - 1, ns, ns + 1]
    edges += [10**13, 10**13 + 1]
    return edges


def state() -> dict[str, Any]:
    stats = [
        [tool, counts] for tool, counts in metrics.get_mcp_tool_call_stats().items()
    ]
    latency = []
    for (tool, status), row in metrics.get_mcp_tool_call_latency_snapshot().items():
        latency.append(
            {
                "tool": tool,
                "status": status,
                "count": row["count"],
                "sum_ns": round(row["sum_seconds"] * 1e9),
                "buckets": [row["buckets"][bound] for bound in BOUNDS],
                "inf": row["buckets"][float("inf")],
            }
        )
    return {"stats": stats, "latency": latency}


async def run_call(
    middleware: metrics.ToolCallCounterMiddleware, tool: str, outcome: str, ns: int
) -> None:
    clock = iter([0.0, ns / 1e9])
    real = metrics.time
    # Only this module sees the stub. The event loop keeps the real clock.
    metrics.time = SimpleNamespace(monotonic=lambda: next(clock))  # ty: ignore[invalid-assignment]
    context = SimpleNamespace(message=SimpleNamespace(name=tool))

    async def call_next(_context: Any) -> str:
        if outcome == "failure":
            raise Boom
        if outcome == "cancel":
            raise asyncio.CancelledError
        return "done"

    try:
        await middleware.on_call_tool(context, call_next)  # ty: ignore[invalid-argument-type]
    except (Boom, asyncio.CancelledError):
        pass
    finally:
        metrics.time = real


async def run_scenario(ops: list[list[Any]]) -> list[dict[str, Any]]:
    metrics.reset_mcp_tool_call_stats()
    middleware = metrics.ToolCallCounterMiddleware()
    states = []
    for op in ops:
        if op[0] == "reset":
            metrics.reset_mcp_tool_call_stats()
        else:
            _, tool, outcome, ns = op
            await run_call(middleware, tool, outcome, ns)
        states.append(state())
    return states


def handwritten() -> list[list[list[Any]]]:
    edges = edge_durations()
    return [
        [["call", "interactive_feedback", "success", 50 * 10**6]],
        [
            ["call", "interactive_feedback", "failure", SECOND],
            ["call", "interactive_feedback", "success", 2 * SECOND],
            ["call", "interactive_feedback", "failure", 700 * SECOND],
        ],
        [
            ["call", "b", "failure", 1],
            ["call", "a", "success", 2],
            ["call", "b", "success", 3],
            ["call", "a", "failure", 4],
        ],
        [
            ["call", "t", "success", 10],
            ["reset"],
            ["call", "u", "failure", 20],
            ["call", "t", "success", 30],
        ],
        [["call", "t", "cancel", 5 * SECOND], ["call", "t", "success", 5 * SECOND]],
        [["call", "t", "success", ns] for ns in edges],
        [["call", "t", "failure", ns] for ns in edges],
    ]


def randomized(rng: random.Random) -> list[list[list[Any]]]:
    edges = edge_durations()
    scenarios = []
    for _ in range(80):
        ops: list[list[Any]] = []
        for _ in range(rng.randint(1, 25)):
            if rng.random() < 0.05:
                ops.append(["reset"])
                continue
            ns = rng.choice(edges) if rng.random() < 0.6 else rng.randint(0, 10**12)
            outcome = rng.choices(["success", "failure", "cancel"], [6, 3, 1])[0]
            ops.append(["call", rng.choice(TOOLS), outcome, ns])
        scenarios.append(ops)
    return scenarios


def main() -> None:
    rng = random.Random(61)
    cases = []
    for ops in [*handwritten(), *randomized(rng)]:
        cases.append({"ops": ops, "states": asyncio.run(run_scenario(ops))})
    write_vectors("mcp_metrics", {"bounds": list(BOUNDS), "scenarios": cases})


if __name__ == "__main__":
    main()
