"""Record vectors for the notification manager, on a clock that only the recorder moves.

The real `NotificationManager` runs here. Four things around it are replaced: the clock, the
thread pool, `as_completed` and `threading.Timer`. They are replaced by a simulation that holds
a queue of events in virtual time. A fake channel takes virtual time to answer, so a scenario of
minutes runs at once, and the same numbers come out each run. Random values are scripted: the
tail of an event id and the jitter of a retry.

A send runs on a real thread, and the simulation passes a baton to it: the thread runs from the
start of the send until the channel waits for its virtual time, and again from the end of that
wait until the send is done. So the manager updates its stats at the time the send ends, as it
does in real life, and two sends that overlap end in the order of their times.

Only one thing runs at a time. A round of sends blocks until the sends are done, and a timer
that is due meanwhile would have to run inside it. The recorder refuses such a scenario
(`ScenarioError`), and so it refuses a step that ends inside a round, and an event that lands on
the exact time of a step or of a deadline. Every time in a scenario is a multiple of 0.125 s, so
that float sums are exact and the Rust replay on tokio's paused clock, which counts whole
milliseconds, gives equal numbers.

A scenario has a config, two options (`trigger_delay`, `fallback_enabled`), the fake channels to
register, the callbacks to record, an optional file that a last run left behind, and steps:
`send`, `advance`, `status`, `config`, `register`, `shutdown`, `restart`, `retract`,
`wait_retractions`. Each step records its result, the virtual time at its end, the log of calls
since the last step, and the text of the in-flight file.

A fake channel answers from a script. An answer can also shut the manager down when it is due,
which is how a scenario reaches a shutdown in the middle of a round. The pool then cancels the
sends that wait in line, and `as_completed` is never told about them, as in CPython: the round
waits for its deadline.

Other groups call one function of the baseline on a list of inputs: the rounding of the
rates in `get_status`, the time stamp of the in-flight file, the reading of that file, and the
latency histogram.
"""

from __future__ import annotations

import copy
import heapq
import itertools
import json
import logging
import math
import random
import stat
import tempfile
import threading
from collections.abc import Callable, Iterator
from concurrent.futures import CancelledError
from contextlib import ExitStack
from datetime import UTC, datetime
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

from _notify import python_config, section_of
from _util import write_vectors

import ai_intervention_agent.notification_manager as manager_module
import ai_intervention_agent.notification_providers as providers_module
from ai_intervention_agent.notification_manager import NotificationManager
from ai_intervention_agent.notification_models import (
    NotificationEvent,
    NotificationTrigger,
    NotificationType,
)

logging.disable(logging.CRITICAL)

T0 = 1700000000.0
WORKERS = 4
INFLIGHT_FILE = "notification_inflight.json"
PENDING, RUNNING, FINISHED, CANCELLED = range(4)


class ScenarioError(BaseException):
    """The scenario asks for something that the simulation cannot reproduce.

    It is not an `Exception`, so that the `except Exception` blocks of the manager let it through.
    """


def require_eighths(seconds: float) -> float:
    """A time that tokio's millisecond clock and a float sum both keep exactly."""
    if seconds * 8 != round(seconds * 8):
        raise ScenarioError(f"{seconds} s is not a multiple of 0.125 s")
    return seconds


class Sim:
    """Virtual time and the queue of what happens in it."""

    def __init__(self, start: float) -> None:
        self.now = start
        self.log: list[dict[str, Any]] = []
        self.executor: FakeExecutor | None = None
        self._heap: list[tuple[float, int, str, Callable[[], None], Any]] = []
        self._order = itertools.count()

    def clock(self) -> float:
        return self.now

    def schedule(
        self, at: float, kind: str, run: Callable[[], None], token: Any = None
    ) -> None:
        heapq.heappush(self._heap, (at, next(self._order), kind, run, token))

    def peek(self) -> tuple[float, int, str, Callable[[], None], Any] | None:
        while (
            self._heap and self._heap[0][4] is not None and self._heap[0][4].cancelled
        ):
            heapq.heappop(self._heap)
        return self._heap[0] if self._heap else None

    def run_next(self) -> None:
        at, _, _, run, _ = heapq.heappop(self._heap)
        self.now = max(self.now, at)
        run()

    def advance(self, target: float) -> None:
        while (top := self.peek()) is not None and top[0] <= target:
            if top[0] == target:
                raise ScenarioError(f"a step lands on an event at {target}")
            self.run_next()
        if self.now > target:
            raise ScenarioError(f"a step ends inside a round, at {target}")
        self.now = target

    def idle(self) -> bool:
        executor = self.executor
        return executor is None or (executor.running == 0 and not executor.queue)

    def record(self, entry: dict[str, Any]) -> None:
        self.log.append(entry)

    def drain(self) -> list[dict[str, Any]]:
        out, self.log = self.log, []
        return out


SIM = Sim(T0)
MANAGER: NotificationManager | None = None


WORKER_OF: dict[int, Worker] = {}


class Worker:
    """A thread that runs one send, and gives the baton back each time it waits."""

    def __init__(self, future: FakeFuture) -> None:
        self.future = future
        self._go = threading.Event()
        self._back = threading.Event()
        self._finished = False
        self._thread = threading.Thread(target=self._main, daemon=True)

    def start(self) -> None:
        self._thread.start()
        self._wait_back()

    def _main(self) -> None:
        WORKER_OF[threading.get_ident()] = self
        try:
            self.future.value = self.future.fn(*self.future.args)
        except BaseException as error:
            self.future.error = error
        finally:
            self._finished = True
            self._back.set()

    def sleep_until(self, at: float) -> None:
        """Called by the worker thread: wait until the simulation reaches `at`."""
        SIM.schedule(at, "worker", self.resume)
        self._back.set()
        self._go.wait()
        self._go.clear()

    def resume(self) -> None:
        """Called by the simulation: let the worker run on until it waits or ends."""
        self._go.set()
        self._wait_back()

    def _wait_back(self) -> None:
        self._back.wait()
        self._back.clear()
        if self._finished:
            SIM.schedule(SIM.now, "worker", self.future.finish)


class FakeFuture:
    def __init__(
        self,
        executor: FakeExecutor,
        fn: Callable[..., Any],
        args: tuple[Any, ...],
        order: int,
    ) -> None:
        self.executor = executor
        self.fn = fn
        self.args = args
        self.order = order
        self.state = PENDING
        self.value: Any = None
        self.error: BaseException | None = None
        self.finished_at = 0.0

    def start(self) -> None:
        self.state = RUNNING
        Worker(self).start()

    def finish(self) -> None:
        self.state = FINISHED
        self.finished_at = SIM.now
        self.executor.running -= 1
        self.executor.dispatch()

    def done(self) -> bool:
        return self.state in (FINISHED, CANCELLED)

    def cancel(self) -> bool:
        if self.state == PENDING:
            self.state = CANCELLED
            self.executor.queue.remove(self)
            return True
        return self.state == CANCELLED

    def result(self, timeout: float | None = None) -> Any:
        if self.state == CANCELLED:
            raise CancelledError()
        if self.error is not None:
            raise self.error
        return self.value


class FakeThread:
    def __init__(self, executor: FakeExecutor) -> None:
        self.executor = executor

    def join(self, timeout: float | None = None) -> None:
        """Wait until the running sends are done, or until `timeout` has passed."""
        limit = SIM.clock() + (timeout if timeout is not None else 1e12)
        while self.executor.running:
            top = SIM.peek()
            if top is None:
                raise ScenarioError("a running send never ends")
            if top[0] == limit:
                raise ScenarioError("an event lands on the end of a join")
            if top[0] > limit:
                SIM.now = max(SIM.now, limit)
                return
            if top[2] == "timer":
                raise ScenarioError("a timer fires inside a join")
            SIM.run_next()


class FakeExecutor:
    """Four workers. A send that finds none free waits in line, as in `ThreadPoolExecutor`."""

    def __init__(self, workers: int = WORKERS, **_: Any) -> None:
        self.workers = workers
        self.queue: list[FakeFuture] = []
        self.running = 0
        self.closed = False
        self.submitted = 0
        SIM.executor = self

    def submit(self, fn: Callable[..., Any], *args: Any) -> FakeFuture:
        if self.closed:
            raise RuntimeError("cannot schedule new futures after shutdown")
        future = FakeFuture(self, fn, args, self.submitted)
        self.submitted += 1
        self.queue.append(future)
        self.dispatch()
        return future

    def dispatch(self) -> None:
        while self.running < self.workers and self.queue:
            future = self.queue.pop(0)
            self.running += 1
            future.start()

    def shutdown(self, wait: bool = True, cancel_futures: bool = False) -> None:
        self.closed = True
        if cancel_futures:
            for future in self.queue:
                future.state = CANCELLED
            self.queue.clear()
        if wait:
            FakeThread(self).join(None)

    @property
    def _threads(self) -> list[FakeThread]:
        return [FakeThread(self) for _ in range(self.running)]


def fake_as_completed(
    futures: Any, timeout: float | None = None
) -> Iterator[FakeFuture]:
    futures = list(futures)
    deadline = None if timeout is None else SIM.clock() + timeout
    yielded: set[FakeFuture] = set()
    while len(yielded) < len(futures):
        # `as_completed` knows a future only when it ends. One that `shutdown` cancelled is
        # never told to it, so the round keeps waiting for it until its deadline.
        ready = sorted(
            (f for f in futures if f.state == FINISHED and f not in yielded),
            key=lambda f: (f.finished_at, f.order),
        )
        if ready:
            yielded.add(ready[0])
            yield ready[0]
            continue
        top = SIM.peek()
        if deadline is not None and (top is None or top[0] > deadline):
            SIM.now = max(SIM.now, deadline)
            raise TimeoutError(f"{len(futures) - len(yielded)} futures unfinished")
        if top is None:
            raise ScenarioError("nothing is left that could finish a send")
        if top[0] == deadline:
            raise ScenarioError("an event lands on the deadline of a round")
        if top[2] == "timer":
            raise ScenarioError("a timer fires inside a round")
        SIM.run_next()


class FakeTimer:
    def __init__(
        self, interval: float, function: Callable[..., Any], *_: Any, **__: Any
    ) -> None:
        self.interval = require_eighths(interval)
        self.function = function
        self.daemon = False
        self.cancelled = False

    def start(self) -> None:
        SIM.schedule(SIM.now + self.interval, "timer", self.function, token=self)

    def cancel(self) -> None:
        self.cancelled = True


class FakeThreading:
    Timer = FakeTimer

    def __getattr__(self, name: str) -> Any:
        return getattr(threading, name)


class FakeTime:
    def time(self) -> float:
        return SIM.clock()

    def monotonic(self) -> float:
        return SIM.clock()


class Scripted:
    """Values that a scenario hands out in order."""

    def __init__(self, values: list[Any]) -> None:
        self._values = iter(values)

    def next(self) -> Any:
        try:
            return next(self._values)
        except StopIteration:
            raise ScenarioError("the scenario ran out of scripted values") from None


class FakeProvider:
    """A channel that answers as its script says and logs what the manager asks of it."""

    def __init__(self, kind: str, script: dict[str, Any] | None, logged: bool) -> None:
        script = script or {}
        self.kind = kind
        self.logged = logged
        self.outcomes = script.get("outcomes", [])
        self.default = script.get("default", {"ok": True, "duration": 0.0})
        self.retract_result = script.get("retract_result", True)
        self.wait_result = script.get("wait_result", True)
        self.background_raises = script.get("background_raises")
        self.calls = 0

    def _log(self, entry: dict[str, Any]) -> None:
        if self.logged:
            SIM.record({**entry, "type": self.kind, "t": SIM.clock()})

    def send(self, event: NotificationEvent) -> bool:
        index = self.calls
        self.calls += 1
        outcome = self.outcomes[index] if index < len(self.outcomes) else self.default
        self._log({"k": "send", "event": event.id, "retry": event.retry_count})
        worker = WORKER_OF.get(threading.get_ident())
        if worker is None:
            raise ScenarioError("a channel is asked to send outside a worker")
        if require_eighths(outcome["duration"]) > 0:
            worker.sleep_until(SIM.now + outcome["duration"])
        for key, value in outcome.get("metadata", {}).items():
            event.metadata[key] = copy.deepcopy(value)
        if outcome.get("shutdown"):
            if MANAGER is None:
                raise ScenarioError("a channel shuts down a manager that is not there")
            MANAGER.shutdown(wait=False, grace_period=0.0)
        if "raise" in outcome:
            name, _, message = outcome["raise"].partition(": ")
            raise type(name, (Exception,), {})(message)
        return bool(outcome["ok"])

    def close(self) -> None:
        self._log({"k": "close"})

    def retract_in_background(self, task_id: str) -> None:
        self._log({"k": "retract_background", "task": task_id})
        if self.background_raises:
            name, _, message = self.background_raises.partition(": ")
            raise type(name, (Exception,), {})(message)

    def retract(self, task_id: str, timeout: float | None) -> bool:
        self._log({"k": "retract", "task": task_id, "timeout": timeout})
        return bool(self.retract_result)

    def wait_for_retractions(self, timeout: float) -> bool:
        self._log({"k": "wait", "timeout": timeout})
        return bool(self.wait_result)


def callback_for(name: str) -> Callable[..., None]:
    def record(event: NotificationEvent, *args: Any) -> None:
        entry: dict[str, Any] = {
            "k": "callback",
            "name": name,
            "event": event.id,
            "retry": event.retry_count,
            "metadata": copy.deepcopy(event.metadata),
            "t": SIM.clock(),
        }
        if args:
            entry["success_count"] = args[0]
        SIM.record(entry)

    return record


def raising_callback(event: NotificationEvent, *args: Any) -> None:
    SIM.record(
        {"k": "callback", "name": "raising", "event": event.id, "t": SIM.clock()}
    )
    raise RuntimeError("a callback that fails")


def histogram_json(manager: NotificationManager) -> dict[str, Any]:
    """The latency snapshot with the bounds as numbers and the last one as text."""
    out: dict[str, Any] = {}
    for name, state in manager.get_provider_latency_histograms_snapshot().items():
        out[name] = {
            "count": state["count"],
            "sum_seconds": state["sum_seconds"],
            "buckets": [
                ["+Inf" if upper == float("inf") else upper, count]
                for upper, count in state["buckets"].items()
            ],
        }
    return out


def python_updates(values: dict[str, Any]) -> dict[str, Any]:
    """Section names and units to the names and units of the runtime config."""
    out = dict(values)
    if "auto_request_permission" in out:
        out["web_permission_auto_request"] = out.pop("auto_request_permission")
    if "sound_volume" in out:
        out["sound_volume"] = out["sound_volume"] / 100.0
    return out


def run_scenario(spec: dict[str, Any]) -> dict[str, Any]:
    global SIM, MANAGER
    SIM = Sim(spec.get("start", T0))
    directory = Path(tempfile.mkdtemp(prefix="aiia-manager-"))
    inflight = directory / INFLIGHT_FILE
    if spec.get("seed_file") is not None:
        inflight.write_text(spec["seed_file"], encoding="utf-8")

    real_event = manager_module.NotificationEvent

    def make_event(**kwargs: Any) -> NotificationEvent:
        kwargs.setdefault("timestamp", SIM.clock())
        return real_event(**kwargs)

    suffixes = Scripted(spec.get("uuids", []))
    units = Scripted(spec.get("units", []))
    fake_uuid = SimpleNamespace(
        uuid4=lambda: SimpleNamespace(hex=suffixes.next() + "0" * 24)
    )
    fake_random = SimpleNamespace(uniform=lambda a, b: a + (b - a) * units.next())

    steps_out: list[dict[str, Any]] = []
    with ExitStack() as stack:
        for name, value in [
            ("time", FakeTime()),
            ("uuid", fake_uuid),
            ("random", fake_random),
            ("threading", FakeThreading()),
            ("ThreadPoolExecutor", FakeExecutor),
            ("as_completed", fake_as_completed),
            ("_get_inflight_file_dir", lambda: directory),
            ("NotificationEvent", make_event),
        ]:
            stack.enter_context(mock.patch.object(manager_module, name, value))
        stack.enter_context(
            mock.patch.object(
                providers_module,
                "BarkNotificationProvider",
                lambda config: FakeProvider("bark", None, logged=False),
            )
        )

        manager = NotificationManager._create_test_instance()
        MANAGER = manager
        config = python_config(spec["config"])
        options = spec.get("options", {})
        config.trigger_delay = options.get("trigger_delay", 30)
        config.fallback_enabled = options.get("fallback_enabled", True)
        manager.config = config
        manager._executor = FakeExecutor()  # ty: ignore[invalid-assignment]
        if config.bark_enabled:
            manager._update_bark_provider()
        manager._inflight_seen_at_startup = manager._load_persisted_inflight_events()
        registered: dict[str, FakeProvider] = {}
        for name, script in spec.get("providers", {}).items():
            registered[name] = FakeProvider(name, script, logged=True)
            manager.register_provider(NotificationType(name), registered[name])
        for name in spec.get("callbacks", []):
            if name.startswith("raising:"):
                manager.add_callback(name.removeprefix("raising:"), raising_callback)
            else:
                manager.add_callback(name, callback_for(name))

        def do_step(step: dict[str, Any]) -> Any:
            op = step["op"]
            if op == "send":
                ids = []
                for _ in range(step.get("repeat", 1)):
                    types = step.get("types")
                    ids.append(
                        manager.send_notification(
                            step.get("title", "title"),
                            step.get("message", "message"),
                            trigger=NotificationTrigger(
                                step.get("trigger", "immediate")
                            ),
                            types=None
                            if types is None
                            else [NotificationType(t) for t in types],
                            metadata=copy.deepcopy(step.get("metadata")),
                            priority=step.get("priority", "normal"),
                            skip_unavailable=step.get("skip_unavailable", False),
                        )
                    )
                return {"event_ids": ids}
            if op == "advance":
                SIM.advance(step["to"])
                return None
            if op == "status":
                if not SIM.idle():
                    raise ScenarioError("a status while a send is running")
                return {
                    "status": manager.get_status(),
                    "latency": histogram_json(manager),
                }
            if op == "config":
                manager.update_config_without_save(**python_updates(step["set"]))
                return {"config": section_of(manager.config)}
            if op == "register":
                if not step.get("again"):
                    registered[step["type"]] = FakeProvider(
                        step["type"], step.get("script"), logged=True
                    )
                manager.register_provider(
                    NotificationType(step["type"]), registered[step["type"]]
                )
                return None
            if op == "shutdown":
                manager.shutdown(
                    wait=step.get("wait", False), grace_period=step.get("grace", 0.0)
                )
                return None
            if op == "restart":
                manager.restart()
                return None
            if op == "retract":
                manager.retract_task(step["task"], step.get("timeout"))
                return None
            if op == "wait_retractions":
                return {"done": manager.wait_for_retractions(step["timeout"])}
            raise ScenarioError(f"unknown step {op}")

        for step in spec["steps"]:
            try:
                result = do_step(step)
            except ScenarioError as error:
                raise ScenarioError(f"{spec['name']}: {error}") from None
            entry: dict[str, Any] = {
                "result": result,
                "now": SIM.now,
                "log": SIM.drain(),
                "file": None,
                "file_mode": None,
                "directory": sorted(path.name for path in directory.iterdir()),
            }
            if inflight.exists():
                entry["file"] = inflight.read_text(encoding="utf-8")
                entry["file_mode"] = stat.S_IMODE(inflight.stat().st_mode)
            steps_out.append(entry)
    return {**spec, "steps_out": steps_out}


# --- scenario helpers --------------------------------------------------------------------------

OK: dict[str, Any] = {"ok": True, "duration": 0.0}


def ok(duration: float = 0.25, **metadata: Any) -> dict[str, Any]:
    out: dict[str, Any] = {"ok": True, "duration": duration}
    if metadata:
        out["metadata"] = metadata
    return out


def fail(duration: float = 0.25, **metadata: Any) -> dict[str, Any]:
    out: dict[str, Any] = {"ok": False, "duration": duration}
    if metadata:
        out["metadata"] = metadata
    return out


def boom(
    message: str = "boom", type_name: str = "RuntimeError", duration: float = 0.25
) -> dict[str, Any]:
    return {"raise": f"{type_name}: {message}", "duration": duration}


def script(
    *outcomes: dict[str, Any], default: dict[str, Any] | None = None, **extra: Any
) -> dict[str, Any]:
    return {"outcomes": list(outcomes), "default": default or ok(0.25), **extra}


def send(title: str = "title", **kwargs: Any) -> dict[str, Any]:
    return {"op": "send", "title": title, "message": f"{title} body", **kwargs}


def advance(to: float) -> dict[str, Any]:
    return {"op": "advance", "to": T0 + to}


STATUS: dict[str, Any] = {"op": "status"}
ALL_CALLBACKS = [
    "notification_sent",
    "notification_retry_scheduled",
    "notification_fallback",
]
ALL_FAKES = {
    "web": script(ok(0.25)),
    "sound": script(ok(0.5)),
    "bark": script(ok(0.75)),
    "system": script(ok(1.0)),
}

_counter = itertools.count(1)


def scenario(
    name: str, config: dict[str, Any] | None = None, **rest: Any
) -> dict[str, Any]:
    base = next(_counter) * 1000
    return {
        "name": name,
        "config": config or {},
        "start": T0,
        "uuids": rest.pop("uuids", None) or [f"{base + i:08x}" for i in range(260)],
        "units": rest.pop("units", [0.5, 0.25, 0.75, 0.0, 0.125] * 4),
        "providers": rest.pop("providers", {}),
        "callbacks": rest.pop("callbacks", ALL_CALLBACKS),
        **rest,
    }


def scenarios() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []

    out.append(
        scenario(
            "immediate-delivery",
            providers={
                "web": script(ok(0.25, web_notification={"title": "t", "n": 1})),
                "sound": script(ok(0.5)),
            },
            steps=[send("hello"), STATUS],
        )
    )

    out.append(
        scenario(
            "retry-succeeds",
            {"bark_enabled": True, "retry_delay": 2, "retry_count": 3},
            units=[0.5],
            providers={
                "web": script(ok(0.25)),
                "sound": script(ok(0.5)),
                "bark": script(
                    fail(0.75, bark_error={"status_code": 500, "detail": "x"}),
                    ok(0.25),
                ),
            },
            steps=[
                send("first"),
                STATUS,
                advance(1.5),
                send("second", types=["web"]),
                advance(10.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "retries-run-out-then-fallback",
            {"retry_count": 2, "retry_delay": 1},
            units=[0.0, 0.25],
            providers={"bark": script(default=fail(0.5, bark_error="refused"))},
            steps=[send("doomed", types=["bark"]), advance(30.0), STATUS],
        )
    )

    out.append(
        scenario(
            "channels-that-fail",
            {"retry_count": 3, "retry_delay": 1},
            units=[0.0, 0.5, 0.25],
            providers={
                "web": script(boom("bad title", "ValueError")),
                "bark": script(ok(0.5)),
                "system": script(default=fail(0.25)),
            },
            steps=[
                send("mixed", types=["web", "sound", "bark", "system"]),
                advance(20.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "web-and-sound-decide",
            {"retry_count": 2, "retry_delay": 1},
            units=[0.0, 0.5, 0.25, 0.75],
            providers={
                "web": script(default=fail(0.25)),
                "sound": script(default=ok(0.5)),
            },
            steps=[
                send("sound only works", types=["web", "sound"]),
                advance(20.0),
                send("nothing works", types=["web"]),
                advance(60.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "round-times-out-and-queued-sends-are-dropped",
            {"bark_timeout": 1, "retry_count": 1, "retry_delay": 2},
            units=[0.5],
            providers={
                "bark": script(
                    fail(9.0), fail(9.0), fail(9.0), fail(9.0), default=ok(0.25)
                ),
                "web": script(default=ok(0.25)),
                "sound": script(default=ok(0.25)),
            },
            steps=[
                send(
                    "stuck",
                    types=["bark", "bark", "bark", "bark", "web", "sound"],
                ),
                advance(20.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "a-slow-send-keeps-its-place-in-the-pool",
            {"bark_timeout": 1, "retry_count": 0},
            providers={
                "web": script(ok(1.0), ok(0.5)),
                "sound": script(ok(2.0)),
                "bark": script(ok(9.0), ok(1.0)),
                "system": script(ok(3.0)),
            },
            steps=[
                send(
                    "six sends",
                    types=["web", "sound", "bark", "system", "web", "bark"],
                ),
                advance(20.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "delayed-trigger",
            {"retry_count": 0},
            options={"trigger_delay": 30},
            providers=ALL_FAKES,
            steps=[
                send("later", trigger="delayed", types=["web"]),
                STATUS,
                advance(31.0),
                STATUS,
                send("never", trigger="delayed", types=["web"]),
                {"op": "shutdown"},
                advance(100.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "delayed-trigger-with-a-short-delay",
            {"retry_count": 0},
            options={"trigger_delay": 5, "fallback_enabled": False},
            providers={"bark": script(default=fail(0.5))},
            steps=[
                send("short", trigger="delayed", types=["bark"]),
                advance(3.0),
                advance(8.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "triggers-that-are-only-queued",
            providers=ALL_FAKES,
            steps=[
                send("repeat", trigger="repeat", types=["web"]),
                send("feedback", trigger="feedback_received", types=["web"]),
                send("error", trigger="error", types=["web"]),
                advance(100.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "channel-selection",
            {"bark_enabled": False, "system_enabled": False, "retry_count": 0},
            providers=ALL_FAKES,
            steps=[
                send("default"),
                {"op": "config", "set": {"sound_mute": True}},
                send("muted"),
                {"op": "config", "set": {"web_enabled": False}},
                send("nothing"),
                {"op": "config", "set": {"web_enabled": True, "system_enabled": True}},
                send("system"),
                send("skip system", skip_unavailable=True, types=["web", "system"]),
                {"op": "config", "set": {"system_enabled": False}},
                send("skip", skip_unavailable=True, types=["web", "sound", "system"]),
                send("explicit empty", types=[]),
                {"op": "config", "set": {"enabled": False}},
                send("disabled"),
                {"op": "config", "set": {"enabled": True}},
                send("urgent", priority="urgent", types=["web"]),
                send("bogus", priority="bogus", types=["web"]),
                send("meta", types=["web"], metadata={"a": [1, 2], "b": {"c": None}}),
                advance(50.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "bark-is-registered-before-the-settings-turn-it-on",
            {"retry_count": 0},
            steps=[
                {"op": "register", "type": "bark", "script": script(ok(0.5))},
                {"op": "config", "set": {"bark_enabled": True}},
                STATUS,
                send("through the scripted channel", types=["bark"]),
                {"op": "config", "set": {"bark_enabled": False}},
                STATUS,
                {"op": "config", "set": {"bark_enabled": True}},
                STATUS,
                advance(10.0),
            ],
        )
    )

    out.append(
        scenario(
            "a-channel-registered-again",
            {"retry_count": 0},
            providers={"web": script(ok(0.25)), "sound": script(ok(0.25))},
            steps=[
                {"op": "register", "type": "web", "again": True},
                send("same object", types=["web"]),
                {"op": "register", "type": "web", "script": script(ok(0.5))},
                send("new object", types=["web", "sound"]),
                advance(5.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "bark-follows-the-settings",
            {"retry_count": 0},
            providers={"web": script(ok(0.25))},
            steps=[
                STATUS,
                {"op": "config", "set": {"bark_enabled": True}},
                STATUS,
                {"op": "register", "type": "bark", "script": script(ok(0.5))},
                send("with bark", types=["web", "bark"]),
                {"op": "config", "set": {"bark_enabled": True, "retry_count": 4}},
                {"op": "config", "set": {"bark_enabled": False}},
                STATUS,
                send("without bark", types=["web", "bark"]),
                advance(30.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "settings-are-normalized",
            providers={"web": script(ok(0.25))},
            steps=[
                {
                    "op": "config",
                    "set": {
                        "retry_count": 99,
                        "retry_delay": -4,
                        "bark_timeout": 0,
                        "sound_volume": 150,
                        "bark_url": "  https://api.day.app/  ",
                        "bark_device_key": "\tkey\n",
                        "bark_action": "bogus",
                        "bark_level": "CRITICAL",
                    },
                },
                {
                    "op": "config",
                    "set": {
                        "retry_count": -3,
                        "retry_delay": 500,
                        "bark_timeout": 9999,
                        "sound_volume": -5,
                        "bark_action": " HTTPS://x.y/{task_id} ",
                        "bark_volume": 14,
                        "bark_ttl": -1,
                    },
                },
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "shutdown-and-restart",
            {"retry_count": 1, "retry_delay": 1},
            units=[0.0, 0.0],
            providers=ALL_FAKES,
            steps=[
                send("before", types=["web", "sound"]),
                {"op": "shutdown"},
                {"op": "shutdown"},
                send("after shutdown"),
                send("delayed after shutdown", trigger="delayed"),
                STATUS,
                {"op": "restart"},
                {"op": "restart"},
                send("after restart", types=["web", "sound"]),
                advance(30.0),
                STATUS,
            ],
        )
    )

    for name, grace, wait, until in [
        ("shutdown-gives-up-after-a-short-grace", 1.0, False, 30.0),
        ("shutdown-waits-for-a-send-within-the-grace", 5.0, False, 30.0),
        ("shutdown-can-wait-without-a-limit", 0.0, True, 30.0),
        ("shutdown-without-a-grace-does-not-wait", 0.0, False, 30.0),
    ]:
        out.append(
            scenario(
                name,
                {"bark_timeout": 1, "retry_count": 0},
                providers={"bark": script(default=ok(9.0))},
                steps=[
                    send("slow", types=["bark"]),
                    {"op": "shutdown", "grace": grace, "wait": wait},
                    advance(until),
                    STATUS,
                ],
            )
        )

    out.append(
        scenario(
            "retractions",
            providers={
                "bark": script(
                    retract_result=False,
                    wait_result=False,
                    background_raises="RuntimeError: cannot start a thread",
                ),
                "web": script(ok(0.25)),
            },
            steps=[
                {"op": "retract", "task": "task-1"},
                {"op": "retract", "task": "task-2", "timeout": 1.5},
                {"op": "retract", "task": "task-3", "timeout": 0.0},
                {"op": "wait_retractions", "timeout": 2.0},
                {
                    "op": "register",
                    "type": "bark",
                    "script": script(background_raises="ValueError: broken"),
                },
                {"op": "retract", "task": "task-4"},
                {"op": "register", "type": "bark", "script": script()},
                {"op": "retract", "task": "task-5"},
                {"op": "wait_retractions", "timeout": 0.5},
                {"op": "shutdown"},
                {"op": "retract", "task": "task-6", "timeout": 1.0},
                {"op": "wait_retractions", "timeout": 3.0},
                {"op": "register", "type": "bark", "script": script()},
                {"op": "retract", "task": "task-7"},
                {"op": "retract", "task": "task-8", "timeout": 1.0},
                {"op": "wait_retractions", "timeout": 3.0},
            ],
        )
    )

    out.append(
        scenario(
            "retractions-without-a-bark-channel",
            providers={"web": script(ok(0.25))},
            steps=[
                {"op": "retract", "task": "a"},
                {"op": "retract", "task": "b", "timeout": 1.0},
                {"op": "wait_retractions", "timeout": 1.0},
            ],
        )
    )

    fresh = {"saved_at_ts": T0 - 100.0}
    stale = {"saved_at_ts": T0 - 301.0}
    seed = json.dumps(
        {
            "schema_version": 1,
            "saved_at": "2023-11-14T22:13:20+00:00",
            "events": [
                {"id": "old-1", "title": "fresh", **fresh},
                {"id": "old-2", "title": "stale", **stale},
                "not an event",
                {"id": "old-3", "title": "no stamp"},
                {"id": "old-4", "title": "text stamp", "saved_at_ts": "5"},
            ],
        }
    )
    out.append(
        scenario(
            "a-file-from-the-last-run",
            {"retry_count": 0},
            seed_file=seed,
            providers={"web": script(ok(0.25))},
            steps=[
                STATUS,
                send("new", trigger="delayed", types=["web"]),
                STATUS,
                advance(40.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "an-event-in-flight-is-written-with-its-state",
            {"bark_enabled": True, "retry_count": 2, "retry_delay": 4},
            units=[0.5, 0.25],
            providers={
                "bark": script(
                    fail(0.5, bark_error={"status_code": 502, "detail": "bad gateway"}),
                    default=ok(0.25),
                ),
                "web": script(ok(0.25, web_notification={"shown": True})),
            },
            steps=[
                send("retrying", types=["web", "bark"], metadata={"task": "t-1"}),
                send("neighbour", types=["web"], metadata={"emoji": "😀", "q": '"\\'}),
                advance(30.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "the-queue-keeps-200-events",
            providers={"web": script(ok(0.25))},
            steps=[
                {
                    "op": "send",
                    "title": "bulk",
                    "message": "m",
                    "trigger": "delayed",
                    "types": ["web"],
                    "repeat": 230,
                },
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "a-callback-that-raises-does-not-stop-the-others",
            {"retry_count": 1, "retry_delay": 1},
            units=[0.0],
            callbacks=[
                "raising:notification_sent",
                "notification_sent",
                "raising:notification_retry_scheduled",
                "notification_retry_scheduled",
                "raising:notification_fallback",
                "notification_fallback",
            ],
            providers={"bark": script(default=fail(0.25))},
            steps=[send("bad", types=["bark"]), advance(20.0), STATUS],
        )
    )

    out.append(
        scenario(
            "no-retries-and-no-delay",
            {"retry_count": 0, "retry_delay": 0},
            providers={"bark": script(default=fail(0.25))},
            steps=[
                send("no retries", types=["bark"]),
                {"op": "config", "set": {"retry_count": 3}},
                send("instant retries", types=["bark"]),
                advance(10.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "ten-retries",
            {"retry_count": 10, "retry_delay": 1},
            units=[0.0, 0.25, 0.5, 0.75, 0.0, 0.5, 0.25, 0.75, 0.0, 0.5],
            providers={"system": script(default=fail(0.125))},
            steps=[send("many", types=["system"]), advance(200.0), STATUS],
        )
    )

    out.append(
        scenario(
            "retried-channels-are-only-those-that-failed",
            {"retry_count": 3, "retry_delay": 2},
            units=[0.5, 0.5, 0.5],
            providers={
                "bark": script(fail(0.25), ok(0.25), ok(0.25)),
                "system": script(fail(0.5), fail(0.5), ok(0.5)),
                "web": script(default=ok(0.25)),
            },
            steps=[
                send("two channels", types=["web", "bark", "system"]),
                advance(60.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "the-retry-delay-changes-between-rounds",
            {"retry_count": 3, "retry_delay": 0},
            providers={"bark": script(default=fail(0.25))},
            steps=[
                send("instant retries", types=["bark"]),
                advance(10.0),
                {"op": "config", "set": {"retry_delay": 2}},
                send("retries with jitter", types=["bark"]),
                advance(60.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "a-timer-does-not-survive-a-restart",
            {"retry_count": 0},
            options={"trigger_delay": 30},
            providers={"web": script(ok(0.25))},
            steps=[
                send("later", trigger="delayed", types=["web"]),
                {"op": "shutdown"},
                {"op": "restart"},
                {"op": "register", "type": "web", "script": script(ok(0.25))},
                advance(60.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "restart-while-the-sends-still-run",
            {"bark_timeout": 1, "retry_count": 0},
            providers={
                "bark": script(fail(9.0), fail(9.0), fail(9.0), fail(9.0)),
                "web": script(default=ok(0.25)),
            },
            steps=[
                send("stuck", types=["bark", "bark", "bark", "bark"]),
                {"op": "restart"},
                send("waits for a place", types=["web"]),
                advance(30.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "shutdown-in-the-middle-of-a-round",
            {"bark_timeout": 1, "retry_count": 1, "retry_delay": 2},
            units=[0.5],
            providers={
                "bark": script(
                    {**ok(1.0), "shutdown": True}, ok(2.0), ok(2.0), ok(2.0)
                ),
                "system": script(default=ok(0.25)),
            },
            steps=[
                send("exit", types=["bark", "bark", "bark", "bark", "system"]),
                advance(30.0),
                STATUS,
            ],
        )
    )

    out.append(
        scenario(
            "channels-without-a-provider",
            {"retry_count": 1, "retry_delay": 1},
            units=[0.0, 0.0],
            providers={"web": script(ok(0.25))},
            steps=[
                send("counted", types=["web", "sound"]),
                advance(20.0),
                send("skipped", types=["web", "sound"], skip_unavailable=True),
                send("nothing left", types=["sound", "bark"], skip_unavailable=True),
                send("by the settings", skip_unavailable=True),
                advance(40.0),
                STATUS,
            ],
        )
    )

    bark_errors: list[Any] = [
        "x" * 799,
        "x" * 800,
        "x" * 801,
        "x" * 2000,
        "é" * 801,
        "😀" * 800,
        "😀" * 801,
        "e\u0301" * 401,
        "",
        0,
        False,
        [],
        12345,
        1.5,
        1e22,
        True,
        [1, "a", None],
        {"a": None, "b": [1.0, 2.5]},
        list(range(400)),
        {"text": "y" * 900},
    ]
    raised: list[str] = [
        "a" * 785,
        "a" * 786,
        "a" * 787,
        "a" * 3000,
        "é" * 790,
        "😀" * 790,
        "line one\nline two",
        "",
    ]
    cut_steps: list[dict[str, Any]] = []
    for index in range(len(bark_errors)):
        cut_steps += [send(f"bark error {index}", types=["bark"]), STATUS]
    for index in range(len(raised)):
        cut_steps += [send(f"raised {index}", types=["web"]), STATUS]
    cut_steps += [send("both", types=["bark", "system"]), STATUS]
    out.append(
        scenario(
            "error-texts-are-cut-at-800-characters",
            {"retry_count": 0},
            callbacks=[],
            providers={
                "bark": script(
                    *[fail(0.25, bark_error=value) for value in bark_errors],
                    fail(0.25, bark_error="bark says no"),
                ),
                "web": script(*[boom(text) for text in raised]),
                "system": script(default=fail(0.5)),
            },
            steps=cut_steps,
        )
    )

    out.append(
        scenario(
            "an-answer-that-takes-no-time",
            {"retry_count": 0},
            providers={
                "web": script(default=ok(0.0)),
                "system": script(default=fail(0.0)),
            },
            steps=[send("at once", types=["web", "system"]), STATUS],
        )
    )

    for others in (499, 500):
        out.append(
            scenario(
                f"an-id-comes-again-after-{others}-other-events",
                {"retry_count": 0},
                callbacks=[],
                uuids=["aaaaaaaa", *[f"{i:08x}" for i in range(others)], "aaaaaaaa"],
                providers={"web": script(default=ok(0.0))},
                steps=[
                    {
                        "op": "send",
                        "title": "same time",
                        "message": "same id",
                        "types": ["web"],
                        "repeat": others + 2,
                    },
                    STATUS,
                ],
            )
        )

    return out


# --- direct calls ------------------------------------------------------------------------------


def rate_cases() -> list[dict[str, Any]]:
    """`get_status` for hand-made counters: the rates and the event counts that follow."""
    cases: list[dict[str, Any]] = []

    def status_of(stats: dict[str, Any], providers: dict[str, Any]) -> dict[str, Any]:
        manager = NotificationManager._create_test_instance()
        manager._stats.update(stats)
        manager._stats["providers"] = providers
        return manager.get_status()["stats"]

    for attempts in range(41):
        for success in range(attempts + 1):
            stats = status_of({}, {"web": {"attempts": attempts, "success": success}})
            cases.append(
                {
                    "kind": "success_rate",
                    "attempts": attempts,
                    "success": success,
                    "out": stats["providers"]["web"]["success_rate"],
                }
            )
    for count in range(41):
        for total in [0, 1, 3, 5, 7, 9, 13, 99, 100, 333, 1000, 4097, 12345, 99999]:
            stats = status_of(
                {}, {"web": {"latency_ms_count": count, "latency_ms_total": total}}
            )
            cases.append(
                {
                    "kind": "avg_latency_ms",
                    "count": count,
                    "total": total,
                    "out": stats["providers"]["web"]["avg_latency_ms"],
                }
            )
    for total in range(9):
        for succeeded in range(total + 2):
            for failed in range(total + 2):
                stats = status_of(
                    {
                        "events_total": total,
                        "events_succeeded": succeeded,
                        "events_failed": failed,
                    },
                    {},
                )
                cases.append(
                    {
                        "kind": "events",
                        "total": total,
                        "succeeded": succeeded,
                        "failed": failed,
                        "out": {
                            "events_finalized": stats["events_finalized"],
                            "events_in_flight": stats["events_in_flight"],
                            "delivery_success_rate": stats["delivery_success_rate"],
                        },
                    }
                )
    return cases


def time_cases() -> list[dict[str, Any]]:
    """`datetime.fromtimestamp(ts, UTC).isoformat()`, the stamp of the in-flight file."""
    rng = random.Random(11)
    stamps: list[float] = [
        0.0,
        1.0,
        0.5,
        0.0000005,
        0.0000015,
        0.0000025,
        86399.999999,
        86399.9999995,
        T0,
        T0 + 0.5,
        T0 + 0.123456,
        T0 + 0.1234565,
        T0 + 0.1234575,
        T0 + 0.9999995,
        T0 + 0.9999999,
        T0 + 0.25,
        951782400.0,
        951868799.999999,
        4102444800.0,
        253402300799.0,
        253402300799.9999995,
        253402300800.0,
        -1.5,
        -0.0000005,
        -0.9999995,
        -86400.0,
        -62135596800.0,
        -62135596801.0,
        68256000.5,
    ]
    for _ in range(300):
        stamps.append(round(rng.uniform(0, 2.2e9), rng.choice([0, 1, 3, 6, 7])))
    out: list[dict[str, Any]] = []
    for stamp in stamps:
        try:
            text: str | None = datetime.fromtimestamp(stamp, UTC).isoformat()
        except (ValueError, OverflowError, OSError):
            text = None
        out.append({"timestamp": stamp, "iso": text})
    return out


def file_cases() -> list[dict[str, Any]]:
    """What `_load_persisted_inflight_events` keeps of a file that a last run left.

    Near the epoch a missing time stamp (which counts as 0) and a boolean one are not yet old,
    so the clock is also set there: that is where those two rules can be seen.
    """
    out: list[dict[str, Any]] = []
    for now in (T0, 120.0, 300.0, 300.5):
        suffix = "" if now == T0 else f" (clock at {now} s)"
        for case in file_cases_at(now):
            out.append({**case, "name": case["name"] + suffix})
    return out


def file_cases_at(now: float) -> list[dict[str, Any]]:
    def entry(**fields: Any) -> dict[str, Any]:
        return {"id": "e", "title": "t", **fields}

    def file_of(events: Any, schema: Any = 1) -> str:
        return json.dumps({"schema_version": schema, "events": events})

    texts: list[tuple[str, str | None]] = [
        ("no file", None),
        ("empty", ""),
        ("blank", "  \n"),
        ("not json", "{oops"),
        ("trailing text", '{"schema_version": 1, "events": []} x'),
        ("a list", "[]"),
        ("a string", '"x"'),
        ("a number", "3"),
        ("null", "null"),
        ("bom", "\ufeff" + file_of([])),
        ("no events key", json.dumps({"schema_version": 1})),
        ("events is a dict", file_of({"a": 1})),
        ("events is null", file_of(None)),
        ("events is a string", file_of("x")),
        ("empty events", file_of([])),
        ("fresh", file_of([entry(saved_at_ts=now - 1)])),
        ("exactly at the limit", file_of([entry(saved_at_ts=now - 300)])),
        ("just past the limit", file_of([entry(saved_at_ts=now - 300.001)])),
        ("long ago", file_of([entry(saved_at_ts=0)])),
        ("in the future", file_of([entry(saved_at_ts=now + 1000)])),
        ("no stamp", file_of([entry()])),
        ("stamp is null", file_of([entry(saved_at_ts=None)])),
        ("stamp is text", file_of([entry(saved_at_ts=str(now))])),
        ("stamp is true", file_of([entry(saved_at_ts=True)])),
        ("stamp is false", file_of([entry(saved_at_ts=False)])),
        ("stamp is a list", file_of([entry(saved_at_ts=[now])])),
        ("stamp is an int", file_of([entry(saved_at_ts=int(now) - 10)])),
        (
            "entries that are not objects",
            file_of([1, "a", None, [], entry(saved_at_ts=now)]),
        ),
        (
            "many",
            file_of([entry(id=str(i), saved_at_ts=now - i * 40) for i in range(12)]),
        ),
        ("schema 2", file_of([entry(saved_at_ts=now)], schema=2)),
        ("schema 0", file_of([entry(saved_at_ts=now)], schema=0)),
        ("schema as a float", file_of([entry(saved_at_ts=now)], schema=1.0)),
        ("schema as true", file_of([entry(saved_at_ts=now)], schema=True)),
        ("schema as text", file_of([entry(saved_at_ts=now)], schema="1")),
        ("schema null", file_of([entry(saved_at_ts=now)], schema=None)),
        (
            "unicode",
            file_of(
                [entry(title="数据 😀", message="\u2028\x7f", saved_at_ts=now - 5)]
            ),
        ),
    ]
    out: list[dict[str, Any]] = []
    for label, text in texts:
        directory = Path(tempfile.mkdtemp(prefix="aiia-manager-"))
        if text is not None:
            (directory / INFLIGHT_FILE).write_text(text, encoding="utf-8")
        manager = NotificationManager._create_test_instance()
        with (
            mock.patch.object(
                manager_module,
                "_get_inflight_file_dir",
                lambda directory=directory: directory,
            ),
            mock.patch.object(
                manager_module, "time", SimpleNamespace(time=lambda: now)
            ),
        ):
            loaded = manager._load_persisted_inflight_events()
        out.append({"name": label, "file": text, "now": now, "events": loaded})
    return out


def latency_cases() -> list[dict[str, Any]]:
    """`_record_provider_latency_bucket` for lists of durations, as the snapshot shows them.

    The manager never passes a negative duration, so a list with one can only be tried here.
    """
    bounds = [0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
    rng = random.Random(23)
    lists: list[list[float]] = [
        [],
        [-0.001],
        [-5.0, -1e-9],
        [0.0],
        [-0.0, 0.0],
        [-1.0, 0.0, 0.5, -0.5],
        [1e-9, 5e-324, 1e300, 1e6],
        [10.0000001, 11.0],
    ]
    for bound in bounds:
        lists.append([math.nextafter(bound, 0.0)])
        lists.append([bound])
        lists.append([math.nextafter(bound, math.inf)])
        lists.append([bound, bound, bound])
    lists.append([i / 1000 for i in range(0, 12001, 7)])
    lists.append([round(rng.uniform(-1, 12), 3) for _ in range(300)])
    lists.append([round(rng.expovariate(2.0), 4) for _ in range(300)])
    out: list[dict[str, Any]] = []
    for durations in lists:
        manager = NotificationManager._create_test_instance()
        for seconds in durations:
            manager._record_provider_latency_bucket("web", seconds)
        out.append({"durations": durations, "out": histogram_json(manager)})
    return out


def main() -> None:
    data: dict[str, Any] = {
        "scenarios": [run_scenario(spec) for spec in scenarios()],
        "rates": rate_cases(),
        "times": time_cases(),
        "files": file_cases(),
        "latencies": latency_cases(),
    }
    names = [case["name"] for case in data["scenarios"]]
    if len(names) != len(set(names)):
        raise SystemExit("scenario names are not unique")
    write_vectors("notify_manager", data)


if __name__ == "__main__":
    main()
