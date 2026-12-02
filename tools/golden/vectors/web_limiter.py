"""Record vectors for `web::limiter`: the fixed-window arithmetic, with a clock that the recorder moves.

Sets:

- `runs`: a run is a list of requests to one limiter. A request names the time, the client, the
  scope and the policy. The answer is the decision that `_check_limits` leaves in `g`, or `null`
  when no limit applied, with the status that the route would answer.
- `ranking`: `_is_more_limiting` over a grid of decision pairs.
- `refusal`: the 429 answer.

The recorder drives `_check_limits` with the same specs that the app gives it: the default pair
for `default`, one parsed limit for a named policy, and none for `exempt`. The clock is a fake
`time` module in `web_ui_rate_limiter`, so a run takes no time and repeats byte for byte.
"""

from __future__ import annotations

import math
import random
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import flask  # noqa: E402

from ai_intervention_agent import web_ui_rate_limiter as rate_module  # noqa: E402
from ai_intervention_agent.web_ui_rate_limiter import (  # noqa: E402
    WebUiRateLimiter,
    _is_more_limiting,
    _LimitDecision,
    _parse_limit,
)

DEFAULT_LIMITS = ["60 per minute", "10 per second"]
NAMED = [
    "1 per second",
    "2 per second",
    "10 per second",
    "5 per minute",
    "30 per minute",
    "60 per minute",
    "1 per hour",
    "3 per hour",
]
CLIENTS = ["10.0.0.1", "10.0.0.2", "::1", "127.0.0.1", "unknown"]


class FakeClock:
    now = 0.0


CLOCK = FakeClock()
rate_module.time = cast("Any", SimpleNamespace(time=lambda: CLOCK.now))


def new_limiter() -> tuple[flask.Flask, WebUiRateLimiter]:
    app = flask.Flask("web_limiter_recorder")
    return app, WebUiRateLimiter(app, default_limits=DEFAULT_LIMITS)


def specs_of(limiter: WebUiRateLimiter, policy: str) -> list[Any]:
    if policy == "default":
        return limiter._default_limits
    if policy == "exempt":
        return []
    return [_parse_limit(policy)]


def decision_json(decision: Any) -> dict[str, Any] | None:
    if decision is None:
        return None
    return {
        "allowed": decision.allowed,
        "limit": decision.limit,
        "remaining": decision.remaining,
        "reset_at": decision.reset_at,
        "retry_after": decision.retry_after,
    }


def run(requests: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Play `requests` against a new limiter and return each with its decision and status."""
    app, limiter = new_limiter()
    played = []
    for request in requests:
        CLOCK.now = request["t"]
        with app.test_request_context(
            "/x", environ_base={"REMOTE_ADDR": request["client"]}
        ):
            answer = limiter._check_limits(
                specs_of(limiter, request["policy"]), scope=f"scope{request['scope']}"
            )
            decision = getattr(flask.g, "_aiia_rate_limit_decision", None)
            status = 200 if answer is None else flask.make_response(answer).status_code
        played.append(
            {**request, "decision": decision_json(decision), "status": status}
        )
    return played


def step(t: float, client: str, scope: int, policy: str) -> dict[str, Any]:
    return {"t": t, "client": client, "scope": scope, "policy": policy}


BASE = 1_700_000_000.0


def fixed_runs() -> list[list[dict[str, Any]]]:
    runs: list[list[dict[str, Any]]] = []
    # The tenth call in a second passes and the eleventh does not; the next second is fresh.
    runs.append([step(BASE + 0.5, "10.0.0.1", 0, "default") for _ in range(12)])
    runs.append(
        [step(BASE + 0.5, "10.0.0.1", 0, "default") for _ in range(11)]
        + [step(BASE + 1.0, "10.0.0.1", 0, "default")]
        + [step(BASE + 1.2, "10.0.0.1", 0, "default")]
    )
    # 60 calls in a minute, spread over seconds so the second window never fills.
    runs.append(
        [step(BASE + i * 0.5, "10.0.0.1", 0, "default") for i in range(70)]
        + [step(BASE + 60.0, "10.0.0.1", 0, "default")]
    )
    # Another client, another scope and another route do not share a counter.
    runs.append(
        [step(BASE, "10.0.0.1", 0, "default") for _ in range(10)]
        + [step(BASE, "10.0.0.2", 0, "default")]
        + [step(BASE, "10.0.0.1", 1, "default")]
        + [step(BASE, "10.0.0.1", 0, "default")]
        + [step(BASE, "10.0.0.1", 0, "5 per minute")]
    )
    # The named limit of one route, over its edge and into the next window.
    runs.append(
        [step(BASE + 0.1 * i, "10.0.0.1", 2, "5 per minute") for i in range(8)]
        + [step(math.floor(BASE / 60) * 60 + 60, "10.0.0.1", 2, "5 per minute")]
    )
    # The same limit text in the default pair and as a named limit shares one counter.
    runs.append(
        [step(BASE, "10.0.0.1", 0, "60 per minute") for _ in range(30)]
        + [step(BASE + 1.5, "10.0.0.1", 0, "default") for _ in range(5)]
        + [step(BASE + 3.5, "10.0.0.1", 0, "60 per minute") for _ in range(31)]
        + [step(BASE + 4.5, "10.0.0.1", 0, "default")]
    )
    # An exempt route counts nothing.
    runs.append([step(BASE, "10.0.0.1", 0, "exempt") for _ in range(100)])
    # The hour window.
    runs.append(
        [step(BASE + i, "10.0.0.1", 0, "3 per hour") for i in range(5)]
        + [step(math.floor(BASE / 3600) * 3600 + 3600, "10.0.0.1", 0, "3 per hour")]
    )
    # The clock goes back: inside a window, into an older window, then forward again.
    runs.append(
        [step(BASE + 5.5, "10.0.0.1", 0, "default") for _ in range(4)]
        + [step(BASE + 5.1, "10.0.0.1", 0, "default") for _ in range(3)]
        + [step(BASE + 2.5, "10.0.0.1", 0, "default") for _ in range(3)]
        + [step(BASE + 5.9, "10.0.0.1", 0, "default") for _ in range(3)]
        + [step(BASE - 3600 * 5, "10.0.0.1", 0, "default")]
        + [step(BASE + 5.9, "10.0.0.1", 0, "default")]
    )
    # Expired windows are dropped, and a returning client starts at zero.
    runs.append(
        [step(BASE, "10.0.0.1", 0, "default") for _ in range(9)]
        + [step(BASE + 700, "10.0.0.2", 0, "default")]
        + [step(BASE + 0.5, "10.0.0.1", 0, "default")]
        + [step(BASE + 7200, "10.0.0.1", 0, "default")]
    )
    # Times on and next to the edge of a window, to the last bit of the float.
    edges: list[dict[str, Any]] = []
    for period, policy in (
        (1, "1 per second"),
        (60, "5 per minute"),
        (3600, "3 per hour"),
    ):
        for multiple in (1, 7, 28_333_333):
            edge = float(multiple * period)
            for t in (
                math.nextafter(edge, 0.0),
                edge,
                math.nextafter(edge, math.inf),
                edge - 1e-9,
                edge + 1e-9,
            ):
                edges.append(step(t, "10.0.0.1", 0, policy))
    runs.append(edges)
    big: list[dict[str, Any]] = []
    for t in (1e9, 1.7e9 - 2.4e-7, 1.7e9, 4e9 + 0.999999, 2.0**40, 2.0**40 + 0.5):
        big.append(step(t, "10.0.0.1", 0, "default"))
        big.append(step(t, "10.0.0.1", 0, "1 per second"))
        big.append(step(t, "10.0.0.1", 0, "5 per minute"))
    runs.append(big)
    runs.append(
        [step(0.0, "10.0.0.1", 0, "default"), step(0.5, "10.0.0.1", 0, "default")]
    )
    return runs


def random_run(rng: random.Random, count: int) -> list[dict[str, Any]]:
    policies = ["default"] * 5 + NAMED + ["exempt"]
    t = rng.choice([0.0, BASE, BASE + 0.9, 59.5, 3599.0])
    out = []
    for _ in range(count):
        roll = rng.random()
        if roll < 0.5:
            t += rng.random() * 0.2
        elif roll < 0.75:
            t += rng.random() * 3
        elif roll < 0.88:
            t += rng.choice([59.999, 60.0, 61.0, 3599.5, 3600.0, 3601.0, 7200.0])
        elif roll < 0.95:
            t = max(0.0, t - rng.random() * 5)
        else:
            edge = math.floor(t / 60) * 60 + rng.choice([0, 60, 3600])
            t = rng.choice(
                [edge, math.nextafter(edge, 0.0), math.nextafter(edge, math.inf)]
            )
        out.append(
            step(t, rng.choice(CLIENTS[:3]), rng.randint(0, 2), rng.choice(policies))
        )
    return out


def ranking() -> list[dict[str, Any]]:
    cases = []
    values = [
        (allowed, remaining, reset_at)
        for allowed in (True, False)
        for remaining in (0, 1, 5)
        for reset_at in (10, 20)
    ]
    for candidate in values:
        for current in values:
            cases.append(
                {
                    "candidate": list(candidate),
                    "current": list(current),
                    "out": _is_more_limiting(
                        _LimitDecision(
                            allowed=candidate[0],
                            limit=1,
                            remaining=candidate[1],
                            reset_at=candidate[2],
                            retry_after=1,
                        ),
                        _LimitDecision(
                            allowed=current[0],
                            limit=1,
                            remaining=current[1],
                            reset_at=current[2],
                            retry_after=1,
                        ),
                    ),
                }
            )
    return cases


def refusal() -> dict[str, Any]:
    app, limiter = new_limiter()
    CLOCK.now = BASE
    with app.test_request_context("/x", environ_base={"REMOTE_ADDR": "10.0.0.1"}):
        answer = None
        for _ in range(2):
            answer = limiter._check_limits([_parse_limit("1 per second")], scope="s")
        assert answer is not None
        response = flask.make_response(answer)
    return {
        "status": response.status_code,
        "content_type": response.content_type,
        "raw": response.get_data(as_text=True),
    }


def main() -> None:
    rng = random.Random(20260603)
    runs = [run(requests) for requests in fixed_runs()]
    runs.extend(run(random_run(rng, 400)) for _ in range(12))
    write_vectors(
        "web_limiter",
        {"runs": runs, "ranking": ranking(), "refusal": refusal()},
    )


if __name__ == "__main__":
    main()
