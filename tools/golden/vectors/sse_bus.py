"""Record vectors for the SSE bus as a client sees it: scripts run against the real stream.

Each script starts a fresh `_SSEBus` and drives the Flask view of `GET /api/events` through the
test client, so the route, the generator and the bus run as they do in the server. The wall clock
and the monotonic clock are injected. The 25 seconds of the heartbeat do not pass: a queue with
nothing in it answers `get(timeout=25)` at once, and the generator sends its heartbeat.

A script is a list of ops. The recorder keeps what each op shows:

- `emit`, `emit_n`, `pump`, `tick`, `latency`, `bump`, `guard` and `close` change the world.
- `open` starts a stream and shows the head and the first chunk, which a WSGI server pulls at once
  to send the head. `query` and `header` are the `last_event_id` and `Last-Event-ID` that the
  client sends. `guard` gives the stream a token wall that the `guard` op opens and closes. `bare`
  leaves the head out, for scripts that only care about the bus.
- `read` takes `count` chunks, `drain` takes chunks up to the first heartbeat, and both stop when
  the stream ends. `pump` emits and reads one chunk of a stream, `count` times.
- `head` sends `HEAD /api/events`, `stats` shows `stats_snapshot()`, `stats_route` shows the answer
  of `GET /api/system/sse-stats`, `history` shows a part of the ring.

A payload of `{"$blob": n}` is `{"b": "x" * n}` and `{"$wide": n}` is `{"t": "\u4e2d" * n}`. A chunk of
more than 600 characters is shown as its length, its first 120 characters and its last 40.
"""

from __future__ import annotations

import os
import queue
import random
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

TMP = isolate_config()

from ai_intervention_agent import task_queue_singleton  # noqa: E402

task_queue_singleton._default_persist_path = lambda: TMP / "tasks.json"  # ty: ignore[invalid-assignment]

from ai_intervention_agent import web_ui  # noqa: E402
from ai_intervention_agent.web_ui_routes import task as task_routes  # noqa: E402

BASE_URL = "http://127.0.0.1:19792"
START_UNIX = 1_700_000_000.0
ENV_VAR = "AIIA_SSE_SCHEMA_VALIDATE"
HEAD_NAMES = ("content-type", "cache-control", "x-accel-buffering")


class Clock:
    unix = START_UNIX
    mono_ns = 0


class InstantQueue(queue.Queue):
    """`get(timeout=25)` that does not wait: an empty queue is the 25 seconds that passed."""

    def get(self, block: bool = True, timeout: float | None = None) -> Any:
        if timeout is not None:
            return super().get(block=False)
        return super().get(block, timeout)


task_routes.queue = SimpleNamespace(  # ty: ignore[invalid-assignment]
    Queue=InstantQueue, Empty=queue.Empty, Full=queue.Full
)
task_routes.time = SimpleNamespace(  # ty: ignore[invalid-assignment]
    time=lambda: Clock.unix, monotonic_ns=lambda: Clock.mono_ns
)

UI = web_ui.WebFeedbackUI(prompt="sse vectors", task_id="sse", port=19792)
UI.app.config["TESTING"] = True
UI.limiter.enabled = False
CLIENT = UI.app.test_client()


def show(text: str) -> Any:
    if len(text) <= 600:
        return text
    return {"len": len(text), "head": text[:120], "tail": text[-40:]}


def expand(data: Any) -> Any:
    if isinstance(data, dict) and len(data) == 1:
        if "$blob" in data:
            return {"b": "x" * data["$blob"]}
        if "$wide" in data:
            return {"t": "\u4e2d" * data["$wide"]}
    return data


def head_of(response: Any, *, length: bool = True) -> dict[str, Any]:
    head: dict[str, Any] = {name: response.headers.get(name) for name in HEAD_NAMES}
    if length:
        head["has_length"] = "Content-Length" in response.headers
    head["has_connection"] = "Connection" in response.headers
    return head


def take(
    response: Any, count: int | None, until_heartbeat: bool
) -> tuple[list[Any], bool]:
    chunks: list[Any] = []
    ended = False
    iterator = response.response
    while count is None or len(chunks) < count:
        try:
            chunk = next(iterator)
        except StopIteration:
            ended = True
            break
        text = chunk.decode("utf-8")
        chunks.append(show(text))
        if until_heartbeat and text.startswith("event: heartbeat"):
            break
    return chunks, ended


class Run:
    """One script against one fresh bus."""

    def __init__(self, script: dict[str, Any]) -> None:
        Clock.unix = START_UNIX
        Clock.mono_ns = 0
        self.script = script
        self.guard_open = True
        self.streams: dict[str, Any] = {}
        self.out: list[dict[str, Any]] = []
        previous = os.environ.get(ENV_VAR)
        if script.get("env") is None:
            os.environ.pop(ENV_VAR, None)
        else:
            os.environ[ENV_VAR] = script["env"]
        try:
            self.bus = task_routes._SSEBus()
        finally:
            if previous is None:
                os.environ.pop(ENV_VAR, None)
            else:
                os.environ[ENV_VAR] = previous
        task_routes._sse_bus = self.bus

    def run(self) -> list[dict[str, Any]]:
        try:
            for op in self.script["ops"]:
                getattr(self, f"op_{op['op']}")(op)
        finally:
            for response in self.streams.values():
                response.close()
        return self.out

    def op_emit(self, op: dict[str, Any]) -> None:
        self.bus.emit(op["type"], expand(op.get("data")))

    def op_emit_n(self, op: dict[str, Any]) -> None:
        for number in range(1, op["count"] + 1):
            self.bus.emit(op.get("type", "task_changed"), {"n": number})

    def op_tick(self, op: dict[str, Any]) -> None:
        Clock.mono_ns += op["ns"]
        Clock.unix += op["ns"] / 1e9

    def op_latency(self, op: dict[str, Any]) -> None:
        for value in op["values"]:
            self.bus.record_emit_to_deliver_latency_ns(value)

    def op_bump(self, op: dict[str, Any]) -> None:
        del op
        self.bus.bump_heartbeat()

    def op_guard(self, op: dict[str, Any]) -> None:
        self.guard_open = op["open"]

    def op_open(self, op: dict[str, Any]) -> None:
        url = "/api/events" + (f"?{op['query']}" if "query" in op else "")
        headers = {"Last-Event-ID": op["header"]} if "header" in op else {}
        if op.get("guard"):
            # The token wall refuses a client whose token is not right, so no stream starts shut.
            assert self.guard_open, "a guarded stream opens while the guard is open"
            UI._open_stream_guard = lambda: lambda: self.guard_open
        else:
            UI._open_stream_guard = lambda: None
        response = CLIENT.get(url, headers=headers, buffered=False, base_url=BASE_URL)
        self.streams[op["name"]] = response
        first, _ = take(response, 1, False)
        shown: dict[str, Any] = {"op": "open", "name": op["name"]}
        if not op.get("bare"):
            shown |= {"status": response.status_code, "head": head_of(response)}
        self.out.append({**shown, "first": first})

    def op_read(self, op: dict[str, Any], *, until_heartbeat: bool = False) -> None:
        chunks, ended = take(self.streams[op["name"]], op.get("count"), until_heartbeat)
        self.out.append(
            {
                "op": "drain" if until_heartbeat else "read",
                "name": op["name"],
                "chunks": chunks,
                "ended": ended,
            }
        )

    def op_drain(self, op: dict[str, Any]) -> None:
        self.op_read(op, until_heartbeat=True)

    def op_pump(self, op: dict[str, Any]) -> None:
        taken: list[Any] = []
        for number in range(1, op["count"] + 1):
            self.bus.emit(op.get("type", "task_changed"), {"n": number})
            chunks, _ = take(self.streams[op["reader"]], 1, False)
            taken.extend(chunks)
        self.out.append({"op": "pump", "reader": op["reader"], "chunks": taken})

    def op_close(self, op: dict[str, Any]) -> None:
        self.streams.pop(op["name"]).close()

    def op_head(self, op: dict[str, Any]) -> None:
        del op
        response = CLIENT.head("/api/events", base_url=BASE_URL)
        self.out.append(
            {
                "op": "head",
                "status": response.status_code,
                # Axum puts `Content-Length: 0` on every HEAD answer and Python puts none. The
                # server frames a body, so the length is not part of what the route decides.
                "head": head_of(response, length=False),
                "body": response.get_data(as_text=True),
                "subscribers": self.bus.subscriber_count,
            }
        )

    def op_stats(self, op: dict[str, Any]) -> None:
        del op
        self.out.append({"op": "stats", "stats": self.bus.stats_snapshot()})

    def op_stats_route(self, op: dict[str, Any]) -> None:
        del op
        response = CLIENT.get("/api/system/sse-stats", base_url=BASE_URL)
        self.out.append(
            {
                "op": "stats_route",
                "status": response.status_code,
                "content_type": response.headers.get("Content-Type"),
                "body": response.get_data(as_text=True),
            }
        )

    def op_history(self, op: dict[str, Any]) -> None:
        entries = self.bus.history_snapshot()
        if "first" in op:
            entries = entries[: op["first"]]
        if "last" in op:
            entries = entries[-op["last"] :]
        self.out.append(
            {
                "op": "history",
                "entries": [
                    [event_id, payload["type"], show(payload["_serialized"])]
                    for event_id, payload in entries
                ],
            }
        )


def emit(event_type: str, data: Any = None) -> dict[str, Any]:
    return {"op": "emit", "type": event_type, "data": data}


def open_stream(name: str, **extra: Any) -> dict[str, Any]:
    return {"op": "open", "name": name, **extra}


def read(name: str, count: int | None = None) -> dict[str, Any]:
    return {"op": "read", "name": name, "count": count}


def drain(name: str) -> dict[str, Any]:
    return {"op": "drain", "name": name}


def close(name: str) -> dict[str, Any]:
    return {"op": "close", "name": name}


STATS = {"op": "stats"}


def replay_ops(afters: list[Any]) -> list[dict[str, Any]]:
    """Open a stream after each id, take what it holds, and close it."""
    ops: list[dict[str, Any]] = []
    for index, after in enumerate(afters):
        name = f"s{index}"
        ops += [
            open_stream(name, query=f"last_event_id={after}"),
            drain(name),
            close(name),
        ]
    return ops


def opened(name: str, **extra: Any) -> list[dict[str, Any]]:
    """Open a stream, take what it holds, and close it."""
    return [open_stream(name, **extra), drain(name), close(name)]


def latency_math_ops() -> list[dict[str, Any]]:
    rng = random.Random(5)
    pool = [
        125_000,
        375_000,
        5_000,
        15_000,
        4_999,
        1_005_000,
        2_675_000,
        1_115_000,
        0,
        1,
        999_999_999,
        1_000_000,
        123_456_789,
        40_000_000_000,
    ]
    checkpoints = {1, 2, 3, 4, 5, 6, 7, 8, 10, 19, 20, 21, 33, 100, 255, 256, 257}
    checkpoints |= {511, 512, 513, 520, 700, 1100}
    ops: list[dict[str, Any]] = [STATS]
    values: list[int] = []
    for total in range(1, 1101):
        values.append(
            rng.choice(pool) if rng.random() < 0.3 else rng.randint(0, 3_000_000)
        )
        if total in checkpoints:
            ops += [{"op": "latency", "values": values}, STATS]
            values = []
    ops += [{"op": "latency", "values": [-1, -1_000_000, -5]}, STATS]
    return ops


def task_changed_ok() -> dict[str, Any]:
    return {
        "task_id": "t1",
        "old_status": None,
        "new_status": "active",
        "stats": {"total": 1, "pending": 0, "active": 1, "completed": 0, "max": 10},
    }


def scripts() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []

    def add(name: str, ops: list[dict[str, Any]], env: str | None = None) -> None:
        out.append({"name": name, "env": env, "ops": ops})

    add(
        "plain",
        [
            {"op": "emit_n", "count": 3},
            open_stream("a"),
            emit("task_changed", {"task_id": "late"}),
            read("a", 1),
            STATS,
            {"op": "history", "last": 2},
            close("a"),
            STATS,
        ],
    )
    add(
        "replay_from_each_id",
        [
            {"op": "emit_n", "count": 10},
            *replay_ops([0, 1, 2, 5, 8, 9, 10, 11, 50]),
            STATS,
        ],
    )
    add(
        "gap",
        [
            {"op": "emit_n", "count": 200},
            *replay_ops([1, 10, 71, 72, 73, 100, 199, 200]),
            STATS,
        ],
    )
    add(
        "ring_wrap",
        [
            {"op": "emit_n", "count": 130},
            {"op": "history", "first": 2},
            {"op": "history", "last": 2},
            STATS,
            {"op": "emit_n", "count": 126},
            {"op": "history", "first": 1},
            STATS,
        ],
    )
    inputs = [
        "3",
        "%203%20",
        "%2B3",
        "3_0",
        "1_0_0",
        "_3",
        "3_",
        "abc",
        "-1",
        "0",
        "",
        "1e1",
        "%D9%A3",
        "%EF%BC%93",
        "3.0",
        "0x3",
        "99999999999999999999",
        "%E2%80%832%E2%80%83",
        "%C2%A02%C2%A0",
        "1&last_event_id=4",
        "+3",
        "%09%0A3",
        "007",
        "3%00",
        "%20",
        "5",
        "4",
    ]
    headers = ["2", " 4 ", "\xa04\xa0", "x", "-3", ""]
    both = [
        ("last_event_id=2", "4"),
        ("last_event_id=", "4"),
        ("last_event_id=abc", "4"),
        ("other=1", "4"),
        ("last_event_id=0", "4"),
    ]
    ops: list[dict[str, Any]] = [{"op": "emit_n", "count": 5}, *replay_ops(inputs)]
    for index, header in enumerate(headers):
        ops += opened(f"h{index}", header=header)
    for index, (query, header) in enumerate(both):
        ops += opened(f"b{index}", query=query, header=header)
    add("last_event_id_inputs", [*ops, STATS])

    add(
        "backpressure",
        [
            open_stream("slow"),
            open_stream("fast"),
            {"op": "pump", "reader": "fast", "count": 47},
            STATS,
            emit("task_changed", {"n": 48}),
            STATS,
            read("fast", 1),
            drain("slow"),
            emit("task_changed", {"n": 49}),
            drain("slow"),
            read("fast", 1),
            STATS,
        ],
    )
    add(
        "full_queue",
        [
            {"op": "emit_n", "count": 66},
            open_stream("a", query="last_event_id=2"),
            STATS,
            emit("task_changed", {"n": 67}),
            STATS,
            drain("a"),
            STATS,
        ],
    )
    add(
        "several_slow",
        [
            open_stream("a"),
            open_stream("b"),
            open_stream("c"),
            {"op": "emit_n", "count": 47},
            STATS,
            emit("task_changed", {"n": 48}),
            STATS,
            drain("a"),
            drain("b"),
        ],
    )
    add(
        "oversize",
        [
            open_stream("a"),
            emit("task_changed", {"$blob": 262135}),
            emit("task_changed", {"$blob": 262136}),
            emit("task_changed", {"$wide": 87378}),
            emit("task_changed", {"$wide": 87379}),
            emit('we"ird\n\u00e9', {"$blob": 300000}),
            emit("", {"$blob": 300000}),
            drain("a"),
            STATS,
            {"op": "history", "last": 6},
        ],
    )
    add(
        "by_type_cap",
        [
            *[emit(f"type-{n}", {"x": 1}) for n in range(100)],
            STATS,
            emit("one-more", {"x": 1}),
            emit("and-another", {"x": 1}),
            emit("type-5", {"x": 1}),
            STATS,
        ],
    )
    add(
        "by_type_pool_name",
        [
            *[emit(f"type-{n}", {"x": 1}) for n in range(99)],
            emit("__other__", {"x": 1}),
            emit("fresh", {"x": 1}),
            emit("__other__", {"x": 1}),
            STATS,
        ],
    )
    add(
        "payload_kinds",
        [
            open_stream("a"),
            emit("k", None),
            emit("k", False),
            emit("k", 0),
            emit("k", 0.0),
            emit("k", ""),
            emit("k", []),
            emit("k", {}),
            emit("k", True),
            emit("k", 7),
            emit("k", 0.5),
            emit("k", "text"),
            emit("k", [0, None]),
            emit("k", {"a": None}),
            emit("k", {"unicode": "\u00e9\u4e2d\U0001f600", "esc": 'q"\\\n\t\x00\x7f'}),
            emit("k", {"z": 1, "a": {"y": [1, 2.5, 1e16, 1e-05, -0.0]}}),
            emit("k", {"\u00e9": "v", "": ""}),
            drain("a"),
            {"op": "history", "last": 17},
        ],
    )
    add(
        "event_names",
        [
            open_stream("a"),
            emit("", {"a": 1}),
            emit(" ", {"a": 1}),
            emit("a b", {"a": 1}),
            emit("\u00fcn\u00ef", {"a": 1}),
            emit("x" * 200, {"a": 1}),
            emit("task_changed", {"task_id": "t1"}),
            emit("config_changed", {"reason": "config_file_modified"}),
            emit("log_level_changed", {"old_level": "INFO", "new_level": "DEBUG"}),
            drain("a"),
            STATS,
        ],
    )
    add(
        "heartbeats",
        [
            open_stream("a"),
            read("a", 1),
            {"op": "tick", "ns": 25_750_000_000},
            read("a", 1),
            {"op": "tick", "ns": 1_000_000_000},
            read("a", 1),
            {"op": "bump"},
            STATS,
            {"op": "tick", "ns": 100_000_000_000},
            emit("task_changed", {"n": 1}),
            drain("a"),
            STATS,
        ],
    )
    add(
        "guard",
        [
            open_stream("a", guard=True),
            emit("task_changed", {"n": 1}),
            read("a", 1),
            {"op": "guard", "open": False},
            emit("task_changed", {"n": 2}),
            read("a", 1),
            STATS,
            {"op": "guard", "open": True},
            open_stream("b", guard=True),
            {"op": "guard", "open": False},
            read("b", 1),
            STATS,
            {"op": "guard", "open": True},
            open_stream("c", guard=True),
            read("c", 1),
            {"op": "guard", "open": False},
            read("c", 1),
            STATS,
        ],
    )
    add(
        "latency_flow",
        [
            open_stream("a"),
            emit("task_changed", {"n": 1}),
            {"op": "tick", "ns": 1_500_000},
            read("a", 1),
            STATS,
            emit("task_changed", {"n": 2}),
            {"op": "tick", "ns": 250_000},
            read("a", 1),
            emit("task_changed", {"n": 3}),
            {"op": "tick", "ns": 125_000},
            read("a", 1),
            STATS,
            close("a"),
            {"op": "tick", "ns": 5_000_000_000},
            open_stream("b", query="last_event_id=1"),
            drain("b"),
            STATS,
        ],
    )
    add(
        "latency_gap_untimed",
        [
            {"op": "emit_n", "count": 200},
            open_stream("a", query="last_event_id=1"),
            {"op": "tick", "ns": 2_000_000},
            read("a", 2),
            STATS,
        ],
    )
    add("latency_math", latency_math_ops())
    for env in [None, "", "off", "warn", "strict", "  STRICT ", "bogus", "WARN\n"]:
        add(
            f"schema_{env!r}",
            [
                open_stream("a", bare=True),
                emit("task_changed", task_changed_ok()),
                emit("task_changed", {"task_id": "t1"}),
                emit("task_changed", None),
                emit("task_changed", {"task_id": "t1", "extra": 1, "more": 2}),
                emit("config_changed", {"reason": "config_file_modified", "hint": "h"}),
                emit("config_changed", {}),
                emit("log_level_changed", {"old_level": "INFO", "new_level": "DEBUG"}),
                emit("unknown_kind", {"a": 1}),
                emit("oversize_drop", {"original_event_type": "x"}),
                emit("task_changed", {"$blob": 300000}),
                STATS,
                drain("a"),
            ],
            env=env,
        )
    add(
        "head",
        [
            {"op": "head"},
            {"op": "head"},
            STATS,
            open_stream("a"),
            {"op": "head"},
            STATS,
        ],
    )
    add(
        "unsubscribe",
        [
            open_stream("a"),
            open_stream("b"),
            STATS,
            close("a"),
            STATS,
            emit("task_changed", {"n": 1}),
            read("b", 1),
            close("b"),
            STATS,
        ],
    )
    add(
        "independent_queues",
        [
            open_stream("a"),
            emit("task_changed", {"n": 1}),
            open_stream("b"),
            emit("task_changed", {"n": 2}),
            open_stream("c", query="last_event_id=1"),
            emit("task_changed", {"n": 3}),
            drain("a"),
            drain("b"),
            drain("c"),
            STATS,
        ],
    )
    add(
        "stats_route",
        [
            {"op": "stats_route"},
            open_stream("a"),
            emit("z_last", {"x": 1}),
            emit("a_first", {"x": 1}),
            emit("\u00e9clair", {"x": 1}),
            emit("task_changed", {"task_id": "t"}),
            {"op": "tick", "ns": 123_000},
            read("a", 3),
            {"op": "latency", "values": [125_000, 375_000, 2_675_000, 0, 999_999_999]},
            {"op": "stats_route"},
            {"op": "bump"},
            emit("task_changed", {"$blob": 300000}),
            {"op": "stats_route"},
        ],
    )
    return out


def main() -> None:
    data: dict[str, Any] = {"python": sys.version.split()[0], "scripts": []}
    for script in scripts():
        data["scripts"].append({**script, "out": Run(script).run()})
    write_vectors("sse_bus", data)


if __name__ == "__main__":
    main()
