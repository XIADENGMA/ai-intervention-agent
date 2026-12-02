"""Record vectors for the loop that watches the network (`watch_network` and its backoff).

Two sets. `backoff`: the wait after a failed refresh, over scripted calls. `worlds`: the whole
loop over a simulated world, where one tick is one look of the watcher and a script moves the
network, the clocks and the answers of the refresh. The worlds are the scenarios of
`tests/test_mdns_follows_the_network.py`, then random ones. For each world the recorder keeps
the refresh calls (tick, reason, monotonic time), the log lines of the loop, and the state at
the end.
"""

from __future__ import annotations

import random
import sys
import threading
from pathlib import Path
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from _mdns import Lines  # noqa: E402

from ai_intervention_agent import web_ui_mdns_utils as utils  # noqa: E402
from ai_intervention_agent.web_ui_mdns_utils import (  # noqa: E402
    MdnsOutcome,
    NetworkSnapshot,
    watch_network,
)

INTERVAL = utils.MDNS_WATCH_INTERVAL_SECONDS
FROZEN = utils.MDNS_FROZEN_GAP_SECONDS

SnapshotJson = dict[str, Any]


def snap(publish_ip: str | None, *addresses: str) -> SnapshotJson:
    return {"publish_ip": publish_ip, "addresses": list(addresses)}


HOME = snap("192.168.1.10", "192.168.1.10")
OFFICE = snap("10.20.30.40", "10.20.30.40")
HOME_AND_OFFICE = snap("192.168.1.10", "10.20.30.40", "192.168.1.10")
OFFLINE = snap(None)
CAFE = snap("172.20.1.7", "172.20.1.7")
DOCKED = snap(None, "10.0.0.5")
PICTURES = [HOME, OFFICE, HOME_AND_OFFICE, OFFLINE, CAFE, DOCKED]


def to_snapshot(value: SnapshotJson | None) -> NetworkSnapshot | None:
    if value is None:
        return None
    return NetworkSnapshot(value["publish_ip"], tuple(value["addresses"]))


def to_json(value: NetworkSnapshot | None) -> SnapshotJson | None:
    if value is None:
        return None
    return {"publish_ip": value.publish_ip, "addresses": list(value.addresses)}


# ---------------------------------------------------------------- the backoff


def run_backoff(ops: list[list[Any]]) -> list[dict[str, Any]]:
    backoff = utils._Backoff()
    steps = []
    for op in ops:
        result: bool | None = None
        if op[0] == "failed":
            failed_on = to_snapshot(op[2])
            assert failed_on is not None
            backoff.failed(op[1], failed_on)
        elif op[0] == "waiting":
            result = backoff.waiting(op[1])
        else:
            backoff.reset()
        steps.append(
            {
                "result": result,
                "retry_at": backoff.retry_at,
                "delay": backoff.delay,
                "failures": backoff.failures,
                "failed_on": to_json(backoff.failed_on),
            }
        )
    return steps


def backoff_cases(rng: random.Random) -> list[dict[str, Any]]:
    scripts: list[list[list[Any]]] = [
        [["waiting", 0.0], ["waiting", -1.0]],
        [
            ["failed", 100.0, HOME],
            ["waiting", 100.0],
            ["waiting", 109.9],
            ["waiting", 110.0],
        ],
        [["failed", 0.0, HOME]] * 12 + [["waiting", 100.0]],
        [
            ["failed", 50.0, HOME],
            ["failed", 70.0, OFFICE],
            ["reset"],
            ["waiting", 51.0],
        ],
        [["reset"], ["reset"]],
    ]
    for _ in range(60):
        now = rng.choice([0.0, 5000.0, 123456.5])
        ops: list[list[Any]] = []
        for _ in range(rng.randint(1, 25)):
            kind = rng.choice(["failed", "failed", "waiting", "waiting", "reset"])
            now += rng.choice([0.0, 1.0, 3.0, 10.0, 77.5, 600.0])
            if kind == "failed":
                ops.append(["failed", now, rng.choice(PICTURES)])
            elif kind == "waiting":
                ops.append(["waiting", now + rng.choice([-5.0, 0.0, 5.0, 15.0, 400.0])])
            else:
                ops.append(["reset"])
        scripts.append(ops)
    return [{"ops": ops, "steps": run_backoff(ops)} for ops in scripts]


# ---------------------------------------------------------------- the worlds


SNAPSHOT_FAILURE = "the interface list is not readable just now"


class World:
    """The clocks, the network and the publication that `watch_network` sees.

    The specification is plain data: Rust replays the same one. `at` runs its actions at the
    start of a tick, before the watcher looks.
    """

    def __init__(self, spec: dict[str, Any]) -> None:
        self.spec = spec
        self.mono = 5_000.0
        self.wall = 1_800_000_000.0
        self.network = to_snapshot(spec["network"])
        assert self.network is not None
        self.kind = spec["kind"]
        self.basis = to_snapshot(spec["basis"])
        self.tick = 0
        self.calls: list[list[Any]] = []
        self.snapshot_fails = False

    def snapshot(self) -> NetworkSnapshot:
        if self.snapshot_fails:
            raise OSError(SNAPSHOT_FAILURE)
        assert self.network is not None
        return self.network

    def phase(self) -> tuple[Any, NetworkSnapshot | None]:
        return self.kind, self.basis

    def result_for(self, number: int, reason: str) -> MdnsOutcome:
        spec = self.spec
        if number <= len(spec["outcomes"]):
            return spec["outcomes"][number - 1]
        for rule in spec["rules"]:
            if rule["reason"] not in (None, reason):
                continue
            if (
                rule["network"] is not None
                and to_snapshot(rule["network"]) != self.network
            ):
                continue
            return rule["result"]
        if spec["then"] == "auto":
            assert self.network is not None
            return "published" if self.network.publish_ip else "retry"
        return spec["then"]

    def refresh(self, reason: str) -> MdnsOutcome:
        self.calls.append([self.tick, reason, self.mono])
        self.mono += self.spec["refresh_takes"]
        self.wall += self.spec["refresh_takes"]
        number = len(self.calls)
        for when, kind, message in self.spec["raises"]:
            if when in ("all", number):
                raise {
                    "RuntimeError": RuntimeError,
                    "OSError": OSError,
                    "ValueError": ValueError,
                }[kind](message)
        result = self.result_for(number, reason)
        if result == "published":
            self.kind, self.basis = "published", self.network
        elif result == "retry":
            self.kind, self.basis = "failed", self.network
        else:
            self.kind, self.basis = "idle", None
        return result

    def act(self, action: dict[str, Any]) -> None:
        if "network" in action:
            self.network = to_snapshot(action["network"])
        elif "sleep" in action:
            self.wall += action["sleep"]["wall"]
            self.mono += action["sleep"]["mono"]
        elif "snapshot_fails" in action:
            self.snapshot_fails = action["snapshot_fails"]
        elif "phase" in action:
            self.kind = action["phase"][0]
            self.basis = to_snapshot(action["phase"][1])
        else:
            raise AssertionError(action)


class Ticks(threading.Event):
    """A stop event that the world drives: each `wait` is one tick of the watcher."""

    def __init__(self, world: World) -> None:
        super().__init__()
        self.world = world

    def wait(self, timeout: float | None = None) -> bool:
        world = self.world
        world.tick += 1
        if world.tick > world.spec["ticks"]:
            return True
        step = INTERVAL if timeout is None else timeout
        world.mono += step
        world.wall += step
        for tick, action in world.spec["at"]:
            if tick == world.tick:
                world.act(action)
        return False


def run_world(spec: dict[str, Any]) -> dict[str, Any]:
    world = World(spec)
    lines = Lines()
    with patch.object(utils, "logger", lines):
        watch_network(
            world.snapshot,
            world.phase,
            world.refresh,
            Ticks(world),
            interval=INTERVAL,
            clock=lambda: world.mono,
            wall_clock=lambda: world.wall,
        )
    return {
        "spec": spec,
        "calls": world.calls,
        "logs": lines.lines,
        "ended_at": world.tick,
        "phase": [world.kind, to_json(world.basis)],
    }


def world(
    name: str,
    network: SnapshotJson,
    *,
    kind: str = "published",
    basis: SnapshotJson | str | None = "default",
    refresh_takes: float = 2.0,
    ticks: int = 1200,
    outcomes: list[str] | None = None,
    then: str = "auto",
    rules: list[dict[str, Any]] | None = None,
    raises: list[list[Any]] | None = None,
    at: list[list[Any]] | None = None,
) -> dict[str, Any]:
    if basis == "default":
        basis = network if kind == "published" else None
    return {
        "name": name,
        "network": network,
        "kind": kind,
        "basis": basis,
        "refresh_takes": refresh_takes,
        "ticks": ticks,
        "outcomes": outcomes or [],
        "then": then,
        "rules": rules or [],
        "raises": raises or [],
        "at": at or [],
    }


def move(tick: int, network: SnapshotJson) -> list[Any]:
    return [tick, {"network": network}]


def sleep(
    tick: int, seconds: float, *, wall: bool = True, mono: bool = False
) -> list[Any]:
    return [
        tick,
        {"sleep": {"wall": seconds if wall else 0.0, "mono": seconds if mono else 0.0}},
    ]


def rule(
    result: str, *, reason: str | None = None, network: SnapshotJson | None = None
) -> dict[str, Any]:
    return {"reason": reason, "network": network, "result": result}


def scenarios() -> list[dict[str, Any]]:
    flapping = [
        move(tick, OFFICE if tick % 2 else HOME_AND_OFFICE) for tick in range(5, 60)
    ]
    spaced = [
        move(tick, OFFICE if (tick // 4) % 2 else HOME_AND_OFFICE)
        for tick in range(5, 600, 4)
    ]
    short_pause = FROZEN - INTERVAL - 1.0
    return [
        world("an hour on the same network", HOME),
        world("a flap that settles back", HOME, at=[move(5, OFFICE), move(6, HOME)]),
        world("a picture that never holds still", HOME, at=[*flapping, move(60, HOME)]),
        world(
            "nothing published, nothing tried",
            HOME,
            kind="idle",
            at=[move(5, OFFICE), sleep(10, 3600.0)],
        ),
        world(
            "a snapshot that cannot be read",
            HOME,
            at=[
                [3, {"snapshot_fails": True}],
                [8, {"snapshot_fails": False}],
                move(20, OFFICE),
            ],
        ),
        world("a new network", HOME, at=[move(5, OFFICE)]),
        world("an extra interface", HOME, at=[move(5, HOME_AND_OFFICE)]),
        world(
            "the network leaves and returns",
            HOME,
            at=[move(5, OFFLINE), move(50, HOME)],
        ),
        world("two changes close together", HOME, at=[move(5, OFFICE), move(8, HOME)]),
        # The refresh of tick 6 ends. Ticks 7, 8 and 9 are then 3, 6 and 9 seconds after its end.
        # A skew of one second makes tick 9 exactly one spacing, which the rule lets through.
        world(
            "a refresh exactly one spacing after the last",
            HOME,
            at=[move(5, OFFICE), move(7, HOME), sleep(9, 1.0, mono=True)],
        ),
        world(
            "a refresh just short of one spacing after the last",
            HOME,
            at=[move(5, OFFICE), move(7, HOME), sleep(9, 0.5, mono=True)],
        ),
        world("a flapping network is spaced", HOME, ticks=600, at=spaced),
        world("a nap on a clock that stops in sleep", HOME, at=[sleep(5, 3600.0)]),
        world("a nap that both clocks see", HOME, at=[sleep(5, 3600.0, mono=True)]),
        world(
            "a jump of the monotonic clock",
            HOME,
            at=[sleep(5, 3600.0, wall=False, mono=True)],
        ),
        world("the wall clock set back", HOME, at=[sleep(5, -3600.0)]),
        world("a pause below the limit", HOME, at=[sleep(5, short_pause, mono=True)]),
        world(
            "a pause at the limit", HOME, at=[sleep(5, FROZEN - INTERVAL, mono=True)]
        ),
        world(
            "a pause just over the limit",
            HOME,
            at=[sleep(5, FROZEN - INTERVAL + 0.5, mono=True)],
        ),
        world(
            "a slow refresh is not a sleep",
            HOME,
            refresh_takes=FROZEN + 5,
            at=[move(5, OFFICE)],
        ),
        world(
            "a wake with a new network",
            HOME,
            at=[[5, {"sleep": {"wall": 3600.0, "mono": 0.0}}], move(5, OFFICE)],
        ),
        world(
            "a wake without a network",
            HOME,
            at=[
                [5, {"sleep": {"wall": 3600.0, "mono": 0.0}}],
                move(5, OFFLINE),
                move(40, HOME),
            ],
        ),
        world(
            "a wake waits for an address",
            OFFLINE,
            kind="failed",
            basis=OFFLINE,
            at=[sleep(5, 3600.0), move(40, HOME)],
        ),
        world(
            "a first publish without a network",
            OFFLINE,
            kind="failed",
            basis=OFFLINE,
            at=[move(10, HOME)],
        ),
        world(
            "waiting for a network without trying",
            OFFLINE,
            kind="failed",
            basis=OFFLINE,
        ),
        world(
            "retries grow to a cap",
            HOME,
            kind="failed",
            basis=HOME,
            then="retry",
            ticks=3000,
        ),
        world(
            "a new network during the slow retries",
            HOME,
            kind="failed",
            basis=HOME,
            ticks=2000,
            rules=[rule("published", network=OFFICE)],
            then="retry",
            at=[move(1000, OFFICE)],
        ),
        world(
            "a wake during the slow retries",
            HOME,
            kind="failed",
            basis=HOME,
            ticks=2000,
            rules=[rule("published", reason="wake")],
            then="retry",
            at=[sleep(1000, 3600.0)],
        ),
        world(
            "the gaps start again after a wake",
            HOME,
            kind="failed",
            basis=HOME,
            ticks=2000,
            then="retry",
            at=[sleep(1000, 3600.0)],
        ),
        world(
            "a success starts the gaps again",
            HOME,
            kind="failed",
            basis=HOME,
            outcomes=["retry", "retry", "published"],
            then="retry",
            at=[move(600, OFFICE)],
        ),
        # The service is published again at tick 15 or so. At tick 40 the phase falls back to
        # failed, which no real refresh does, so that the next failures show whether the success
        # wiped the count and the delay.
        world(
            "a success wipes the failures before the next ones",
            HOME,
            kind="failed",
            basis=HOME,
            outcomes=["retry", "retry", "published", "retry"],
            then="retry",
            ticks=400,
            at=[[40, {"phase": ["failed", HOME]}]],
        ),
        world(
            "a refresh that raises, every time",
            HOME,
            ticks=3000,
            raises=[["all", "RuntimeError", "bug"]],
            at=[move(5, OFFICE)],
        ),
        world(
            "a refresh that raises once",
            HOME,
            raises=[[1, "RuntimeError", "once"]],
            at=[move(5, OFFICE)],
        ),
        world(
            "a refresh that raises, then works",
            HOME,
            kind="failed",
            basis=HOME,
            ticks=2500,
            raises=[
                [1, "OSError", "no route"],
                [2, "ValueError", "bad"],
                [3, "RuntimeError", "bug"],
            ],
            then="published",
        ),
        world("off ends the loop", HOME, then="off", at=[move(5, OFFICE)]),
        world("a stop that is set at once", HOME, ticks=0, at=[move(1, OFFICE)]),
        world(
            "a published service with no picture",
            HOME,
            kind="published",
            basis=None,
            at=[move(5, OFFICE)],
        ),
        world(
            "a failed service with no picture",
            HOME,
            kind="failed",
            basis=None,
            at=[move(5, OFFICE)],
        ),
        world(
            "a change while the network is unread",
            HOME,
            at=[
                [2, {"snapshot_fails": True}],
                move(3, OFFICE),
                [30, {"snapshot_fails": False}],
            ],
        ),
        world(
            "a wake and a change in the same look",
            HOME,
            kind="failed",
            basis=HOME,
            then="retry",
            ticks=900,
            at=[sleep(200, 3600.0, mono=True), move(200, OFFICE)],
        ),
        world(
            "a phase that turns idle on its own",
            HOME,
            at=[[5, {"phase": ["idle", None]}], move(6, OFFICE), sleep(9, 3600.0)],
        ),
    ]


def random_world(rng: random.Random, index: int) -> dict[str, Any]:
    network = rng.choice(PICTURES)
    kind = rng.choice(["published", "published", "failed", "idle"])
    if kind == "idle" or rng.random() < 0.1:
        basis = None
    else:
        basis = rng.choice([network, network, rng.choice(PICTURES)])
    ticks = rng.randint(40, 700)
    actions: list[list[Any]] = []
    for _ in range(rng.randint(0, 14)):
        tick = rng.randint(1, ticks)
        roll = rng.random()
        if roll < 0.55:
            actions.append(move(tick, rng.choice(PICTURES)))
        elif roll < 0.8:
            seconds = rng.choice(
                [FROZEN - INTERVAL - 1, FROZEN - INTERVAL, 30.0, 300.0, 3600.0, -600.0]
            )
            actions.append(
                sleep(tick, seconds, wall=rng.random() < 0.8, mono=rng.random() < 0.4)
            )
        else:
            actions.append([tick, {"snapshot_fails": rng.random() < 0.5}])
    outcomes = [
        rng.choice(["published", "retry", "retry", "off"][: rng.choice([3, 4])])
        for _ in range(rng.randint(0, 4))
    ]
    rules = [
        rule(
            rng.choice(["published", "retry"]),
            reason=rng.choice([None, "network", "wake", "retry"]),
            network=rng.choice([None, *PICTURES]),
        )
        for _ in range(rng.randint(0, 2))
    ]
    raises: list[list[Any]] = []
    if rng.random() < 0.2:
        raises.append(["all", "RuntimeError", f"bug {index}"])
    for number in rng.sample(range(1, 9), rng.randint(0, 3)):
        raises.append(
            [
                number,
                rng.choice(["RuntimeError", "OSError", "ValueError"]),
                f"fault {number}",
            ]
        )
    return world(
        f"random {index}",
        network,
        kind=kind,
        basis=basis,
        refresh_takes=rng.choice([0.0, 1.0, 2.0, 2.0, 5.0, 12.0, 20.0]),
        ticks=ticks,
        outcomes=outcomes,
        then=rng.choice(["auto", "auto", "retry", "published"]),
        rules=rules,
        raises=raises,
        at=sorted(actions, key=lambda entry: entry[0]),
    )


rng = random.Random(1011)
specs = scenarios()
specs.extend(random_world(rng, index) for index in range(320))

data: dict[str, Any] = {
    "backoff": backoff_cases(rng),
    "worlds": [run_world(spec) for spec in specs],
}
write_vectors("mdns_watch", data)
