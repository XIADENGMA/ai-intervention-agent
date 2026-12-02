"""Record vectors for the lease book (`web_ui_lease.py`).

Four sets. `constants`: the numbers of the module. `holders`: which texts are holder names.
`books`: a script of (time, call) steps on one `LeaseBook`, with the answer of each call.
`watches`: `watch_until_unused` over a simulated clock, where one tick is one wait of the watcher
and a script moves the clock and the leases.

The scripts are the cases of `tests/test_web_ui_lease_book.py`, the edges of the rules that those
tests only touch, and random ones. A step is `[time, name, *arguments]`. The clock reads `time`
at that call, so a script moves time forward by hand and nothing waits.
"""

from __future__ import annotations

import random
import sys
import threading
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent.runtime_constants import (  # noqa: E402
    WEB_UI_EXIT_GRACE_SECONDS,
    WEB_UI_LEASE_TTL_SECONDS,
    WEB_UI_STARTUP_GRACE_SECONDS,
)
from ai_intervention_agent.web_ui_lease import (  # noqa: E402
    CHECK_INTERVAL_SECONDS,
    FROZEN_GAP_SECONDS,
    HOLDER_PATTERN,
    MAX_LEASES,
    LeaseBook,
    TooManyLeases,
    watch_until_unused,
)

Step = list[Any]

A = "holder-aaaa"
B = "holder-bbbb"
C = "holder-cccc"
TTL = 30.0
START = 1000.0


class SetClock:
    """A clock that a script sets. The book never moves it."""

    def __init__(self, now: float) -> None:
        self.now = float(now)

    def __call__(self) -> float:
        return self.now


def apply(book: LeaseBook, call: Step) -> Any:
    name = call[0]
    if name == "renew":
        try:
            return ["ok", book.renew(call[1])]
        except TooManyLeases:
            return ["full"]
    if name == "release":
        was_alive, left = book.release(call[1])
        return [was_alive, left]
    if name == "live":
        return book.live_count()
    if name == "forgive":
        return book.forgive_a_frozen_gap()
    if name == "exit":
        if len(call) == 1:
            return book.should_exit()
        return book.should_exit(exit_grace=call[1], startup_grace=call[2])
    raise AssertionError(call)


def run_book(spec: dict[str, Any]) -> list[Any]:
    clock = SetClock(spec["start"])
    book = LeaseBook(ttl=spec["ttl"], clock=clock)
    answers = []
    for step in spec["steps"]:
        clock.now = float(step[0])
        answers.append(apply(book, step[1:]))
    return answers


def book_case(
    name: str, steps: list[Step], *, ttl: float = TTL, start: float = START
) -> dict[str, Any]:
    return {"name": name, "ttl": ttl, "start": start, "steps": steps}


def at(offset: float, *call: Any, start: float = START) -> Step:
    return [start + offset, *call]


def hand_books() -> list[dict[str, Any]]:
    cases = [
        book_case("a new book holds nothing", [at(0, "live"), at(0, "forgive")]),
        book_case(
            "each holder counts once",
            [
                at(0, "renew", A),
                at(0, "renew", A),
                at(1, "renew", B),
                at(1, "live"),
                at(2, "renew", A),
            ],
        ),
        book_case(
            "a lease ends when nobody renews it in time",
            [
                at(0, "renew", A),
                at(29.9, "live"),
                at(30.0, "live"),
                at(30.0, "renew", A),
                at(59.9, "live"),
                at(60.0, "live"),
            ],
        ),
        book_case(
            "a renewal moves the end forward",
            [
                at(0, "renew", A),
                at(10, "renew", A),
                at(20, "renew", A),
                at(49.9, "live"),
                at(50.0, "live"),
            ],
        ),
        book_case(
            "one lease ending leaves the other",
            [
                at(0, "renew", A),
                at(20, "renew", B),
                at(31, "live"),
                at(31, "renew", C),
                at(51, "live"),
                at(52, "live"),
            ],
        ),
        book_case(
            "a holder whose lease ended can take a new one",
            [
                at(0, "renew", A),
                at(40, "live"),
                at(40, "renew", A),
                at(41, "live"),
            ],
        ),
        book_case(
            "release ends the own lease and counts the rest",
            [
                at(0, "renew", A),
                at(0, "renew", B),
                at(1, "release", A),
                at(1, "live"),
                at(2, "release", B),
                at(2, "live"),
            ],
        ),
        book_case(
            "a second release changes nothing",
            [
                at(0, "renew", A),
                at(0, "renew", B),
                at(1, "release", A),
                at(1, "release", A),
                at(1, "live"),
            ],
        ),
        book_case(
            "a holder that never leased cannot end anything",
            [at(0, "renew", A), at(1, "release", C), at(1, "live"), at(1, "exit")],
        ),
        book_case(
            "a holder whose lease ended cannot release it",
            [
                at(0, "renew", A),
                at(31, "release", A),
                at(31, "live"),
                at(31, "exit"),
                at(42, "exit"),
            ],
        ),
        book_case(
            "a stranger does not restart the wait for an exit",
            [
                at(0, "renew", A),
                at(1, "release", A),
                at(8, "release", C),
                at(11, "exit"),
            ],
        ),
        book_case(
            "a new web ui waits for its first lease",
            [at(0, "exit"), at(29.9, "exit"), at(30.0, "exit"), at(500, "exit")],
        ),
        book_case(
            "a live lease keeps it up",
            [at(0, "renew", A), at(1, "exit"), at(29.9, "exit"), at(30.0, "exit")],
        ),
        book_case(
            "after the last release it waits the exit grace",
            [
                at(0, "renew", A),
                at(5, "release", A),
                at(5, "exit"),
                at(14.9, "exit"),
                at(15.0, "exit"),
            ],
        ),
        book_case(
            "the longer wait of a new web ui ends with its first lease",
            [
                at(25, "renew", A),
                at(26, "release", A),
                at(30, "exit"),
                at(35.9, "exit"),
                at(36.0, "exit"),
            ],
        ),
        book_case(
            "a lease that ends by itself starts the wait at its end",
            [
                at(0, "renew", A),
                at(39.9, "exit"),
                at(40.0, "exit"),
                at(100, "exit"),
            ],
        ),
        book_case(
            "a lease that ended a moment ago does not end the wait yet",
            [at(0, "renew", A), at(35, "exit"), at(39.99, "exit"), at(40.0, "exit")],
        ),
        book_case(
            "a new lease in the gap starts the wait over",
            [
                at(0, "renew", A),
                at(1, "release", A),
                at(8, "renew", B),
                at(9, "release", B),
                at(18, "exit"),
                at(19, "exit"),
            ],
        ),
        book_case(
            "one lease left is enough to stay",
            [
                at(0, "renew", A),
                at(0, "renew", B),
                at(1, "release", A),
                at(500, "renew", B),
                at(501, "exit"),
                at(502, "exit", 0.0, 0.0),
            ],
        ),
        book_case(
            "graces are the arguments of the call",
            [
                at(0, "exit", 5.0, 100.0),
                at(99.9, "exit", 5.0, 100.0),
                at(100, "exit", 5.0, 100.0),
                at(100, "renew", A),
                at(101, "release", A),
                at(105.9, "exit", 5.0, 100.0),
                at(106.0, "exit", 5.0, 100.0),
                at(106.0, "exit", 0.0, 0.0),
            ],
        ),
        book_case(
            "a short lease time",
            [at(0, "renew", A), at(2.4, "live"), at(2.5, "live")],
            ttl=2.5,
        ),
        book_case(
            "a book made at time zero",
            [at(0, "exit", start=0.0), at(30, "exit", start=0.0)],
            start=0.0,
        ),
    ]
    cases.extend(frozen_gap_books())
    cases.extend(limit_books())
    return cases


def frozen_gap_books() -> list[dict[str, Any]]:
    return [
        book_case(
            "a long silence between two checks starts the leases again",
            [
                at(0, "renew", A),
                at(0, "forgive"),
                at(3600, "forgive"),
                at(3600, "live"),
                at(3600, "exit"),
            ],
        ),
        book_case(
            "the forgiven lease ends after a full lease time without a renewal",
            [
                at(0, "renew", A),
                at(3600, "forgive"),
                at(3629, "live"),
                at(3631, "live"),
            ],
        ),
        book_case(
            "the usual pause between checks is not a gap",
            [at(0, "renew", A), *[at(2.0 * k, "forgive") for k in range(1, 11)]],
        ),
        book_case(
            "the limit is the longest pause that is not a gap",
            [
                at(FROZEN_GAP_SECONDS, "forgive"),
                at(2 * FROZEN_GAP_SECONDS + 0.5, "forgive"),
            ],
        ),
        book_case(
            "a pause just over the limit",
            [at(15.0, "forgive"), at(30.1, "forgive"), at(45.1, "forgive")],
        ),
        book_case(
            "a gap restarts the wait of a book without leases",
            [
                at(0, "renew", A),
                at(0, "release", A),
                at(3600, "forgive"),
                at(3600, "exit"),
                at(3610, "exit"),
            ],
        ),
        book_case(
            "a gap restarts the wait of a book that never had a lease",
            [at(3600, "forgive"), at(3629, "exit"), at(3630, "exit")],
        ),
        book_case(
            "a lease that ended and was not dropped comes back with the gap",
            [at(0, "renew", A), at(3600, "forgive"), at(3600, "live")],
        ),
        book_case(
            "a lease that was dropped before the gap stays gone",
            [
                at(0, "renew", A),
                at(40, "live"),
                at(3600, "forgive"),
                at(3600, "live"),
                at(3600, "exit"),
            ],
        ),
        book_case(
            "two gaps in a row",
            [
                at(0, "renew", A),
                at(100, "forgive"),
                at(200, "forgive"),
                at(200, "live"),
                at(229.9, "live"),
                at(230.0, "live"),
            ],
        ),
    ]


def limit_books() -> list[dict[str, Any]]:
    holders = [f"holder-{n:04d}" for n in range(MAX_LEASES + 4)]
    fill: list[Step] = [at(0, "renew", name) for name in holders[:MAX_LEASES]]
    return [
        book_case(
            "a full book turns a new holder away",
            [
                *fill,
                at(0, "renew", holders[MAX_LEASES]),
                at(0, "live"),
                at(1, "renew", holders[MAX_LEASES + 1]),
            ],
        ),
        book_case(
            "a full book still renews the holders it has",
            [
                *fill,
                at(5, "renew", holders[0]),
                at(5, "renew", holders[MAX_LEASES - 1]),
                at(5, "renew", holders[MAX_LEASES]),
            ],
        ),
        book_case(
            "ended leases make room",
            [
                *fill,
                at(0, "renew", holders[MAX_LEASES]),
                at(31, "renew", holders[MAX_LEASES]),
                at(31, "live"),
            ],
        ),
        book_case(
            "a release makes room",
            [
                *fill,
                at(1, "release", holders[7]),
                at(1, "renew", holders[MAX_LEASES]),
                at(1, "renew", holders[MAX_LEASES + 1]),
                at(1, "live"),
            ],
        ),
        book_case(
            "a refused holder is not remembered",
            [
                *fill,
                at(1, "renew", holders[MAX_LEASES]),
                at(2, "release", holders[MAX_LEASES]),
                at(2, "live"),
                at(2, "exit"),
            ],
        ),
        book_case(
            "a book that refuses still drops the ended leases first",
            [
                *[at(0, "renew", name) for name in holders[:200]],
                *[at(20, "renew", name) for name in holders[200:MAX_LEASES]],
                at(31, "renew", holders[MAX_LEASES]),
                at(31, "live"),
            ],
        ),
    ]


STEP_GAPS = [
    0.0,
    0.1,
    0.25,
    0.5,
    1.0,
    1.3,
    2.0,
    2.0,
    5.0,
    9.9,
    10.0,
    10.1,
    14.9,
    15.0,
    15.1,
    29.9,
    30.0,
    30.1,
    31.0,
    45.0,
    100.0,
    3600.0,
]


def random_book(rng: random.Random, index: int) -> dict[str, Any]:
    ttl = rng.choice([30.0, 30.0, 30.0, 5.0, 2.5, 0.5, 120.0])
    start = rng.choice([0.0, 1000.0, 5000.5, 123456.789])
    pool = [f"holder-{n:04d}" for n in range(rng.choice([1, 2, 3, 5, 12]))]
    now = start
    steps: list[Step] = []
    for _ in range(rng.randint(5, 70)):
        now += rng.choice(STEP_GAPS)
        kind = rng.choices(
            ["renew", "release", "live", "forgive", "exit", "graces"],
            weights=[6, 4, 2, 3, 3, 1],
        )[0]
        if kind in ("renew", "release"):
            steps.append([now, kind, rng.choice(pool)])
        elif kind == "graces":
            steps.append(
                [
                    now,
                    "exit",
                    rng.choice([0.0, 5.0, 10.0]),
                    rng.choice([0.0, 30.0, 90.0]),
                ]
            )
        else:
            steps.append([now, kind])
    return book_case(f"random {index}", steps, ttl=ttl, start=start)


def holder_texts() -> list[str]:
    alphabet = "abcXYZ019_-"
    rng = random.Random(11)
    texts = [
        "",
        "short",
        "has space",
        "line\nbreak",
        "12345678",
        "a" * 64,
        "a" * 65,
        "A1_b-2c3",
        "0123456789abcdef0123456789abcdef",
        "a/b/c/d/e/f",
        "名字名字名字名字名字",
        "holder-aaaa\n",
        "\nholder-aaaa",
        "holder-aaaa ",
        " holder-aaaa",
        "holder.aaaa",
        "holder-aaaa\x00",
        "ｈｏｌｄｅｒ１２３４",
        "holder-\u0661\u0662\u0663\u0664",
        "holder-\u017f\u212a\u0131",
        "h" * 7,
        "h" * 8,
        "h" * 63,
    ]
    for length in range(72):
        texts.append("".join(rng.choice(alphabet) for _ in range(length)))
    base = "holder-aaaa"
    for bad in ["\n", " ", ".", "é", "中", "\u0661", "\u212a", "\x00", "+", "/", "\\"]:
        for position in (0, 5, len(base)):
            texts.append(base[:position] + bad + base[position:])
    texts.extend(tricky_strings(21, 200, 12))
    return texts


def holder_cases() -> list[dict[str, Any]]:
    return [
        {"text": text, "ok": HOLDER_PATTERN.fullmatch(text) is not None}
        for text in holder_texts()
    ]


# ---------------------------------------------------------------- the watcher


class World:
    """The clock, the book and the script of one watch.

    `setup` runs before the watcher starts. `at` runs its actions at the start of a tick, before
    the clock moves by the interval. `on_call` runs its actions inside the call that has that
    number. `answers` are the answers of the calls: `none`, `true` or `false`.
    """

    def __init__(self, spec: dict[str, Any]) -> None:
        self.spec = spec
        self.clock = SetClock(spec["start"])
        self.book = LeaseBook(ttl=spec["ttl"], clock=self.clock)
        self.tick = 0
        self.calls: list[list[float]] = []

    def act(self, action: Step) -> None:
        if action[0] == "renew":
            self.book.renew(action[1])
        elif action[0] == "release":
            self.book.release(action[1])
        elif action[0] == "sleep":
            self.clock.now += action[1]
        else:
            raise AssertionError(action)

    def on_unused(self) -> bool | None:
        self.calls.append([self.tick, self.clock.now])
        number = len(self.calls)
        for action in self.spec["on_call"].get(str(number), []):
            self.act(action)
        answers = self.spec["answers"]
        answer = answers[number - 1] if number <= len(answers) else "none"
        return {"none": None, "true": True, "false": False}[answer]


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
        for tick, action in world.spec["at"]:
            if tick == world.tick:
                world.act(action)
        assert timeout is not None
        world.clock.now += timeout
        return False


def run_world(spec: dict[str, Any]) -> dict[str, Any]:
    world = World(spec)
    for action in spec["setup"]:
        world.act(action)
    watch_until_unused(
        world.book, Ticks(world), world.on_unused, interval=spec["interval"]
    )
    return {
        "spec": spec,
        "calls": world.calls,
        "ended_at": world.tick,
        "now": world.clock.now,
        "live": world.book.live_count(),
        "exit": world.book.should_exit(),
    }


def world(
    name: str,
    *,
    ticks: int,
    setup: list[Step] | None = None,
    at_ticks: list[Step] | None = None,
    answers: list[str] | None = None,
    on_call: dict[str, list[Step]] | None = None,
    interval: float = CHECK_INTERVAL_SECONDS,
    ttl: float = TTL,
    start: float = START,
) -> dict[str, Any]:
    return {
        "name": name,
        "start": start,
        "ttl": ttl,
        "interval": interval,
        "ticks": ticks,
        "setup": setup or [],
        "at": at_ticks or [],
        "answers": answers or [],
        "on_call": on_call or {},
    }


def renewals(holder: str, every: int, until: int) -> list[Step]:
    return [[tick, ["renew", holder]] for tick in range(every, until, every)]


def hand_worlds() -> list[dict[str, Any]]:
    def sleep(tick: int, seconds: float) -> Step:
        return [tick, ["sleep", seconds]]

    return [
        world("a lease that nobody renews", ticks=60, setup=[["renew", A]]),
        world(
            "a lease that is renewed every ten seconds",
            ticks=200,
            setup=[["renew", A]],
            at_ticks=renewals(A, 5, 200),
        ),
        world("a book that never had a lease", ticks=40),
        world(
            "a book that never had a lease, then a lease",
            ticks=40,
            at_ticks=[[10, ["renew", A]]],
        ),
        world(
            "a release and a wait",
            ticks=40,
            setup=[["renew", A]],
            at_ticks=[[3, ["release", A]]],
        ),
        world(
            "a call that declines and a lease that ends later",
            ticks=80,
            setup=[["renew", A]],
            on_call={"1": [["renew", B]]},
            answers=["false"],
        ),
        world(
            "calls that decline again and again",
            ticks=300,
            setup=[["renew", A]],
            on_call={
                "1": [["renew", B]],
                "2": [["renew", C]],
                "3": [["renew", A]],
            },
            answers=["false", "false", "false", "true"],
        ),
        world(
            "a call that answers true",
            ticks=80,
            setup=[["renew", A]],
            answers=["true"],
        ),
        world("a stop that comes at once", ticks=0, setup=[["renew", A]]),
        world(
            "a sleep of the computer does not end a lease",
            ticks=10,
            setup=[["renew", A]],
            at_ticks=[sleep(5, 3600.0)],
        ),
        world(
            "a holder that died in the sleep still makes the web ui leave",
            ticks=40,
            setup=[["renew", A]],
            at_ticks=[sleep(5, 3600.0)],
        ),
        world(
            "a sleep on a book without leases",
            ticks=40,
            at_ticks=[sleep(5, 3600.0)],
        ),
        world(
            "a sleep just under the limit",
            ticks=40,
            setup=[["renew", A]],
            at_ticks=[sleep(5, FROZEN_GAP_SECONDS - CHECK_INTERVAL_SECONDS - 0.5)],
        ),
        world(
            "a sleep at the limit",
            ticks=40,
            setup=[["renew", A]],
            at_ticks=[sleep(5, FROZEN_GAP_SECONDS - CHECK_INTERVAL_SECONDS)],
        ),
        world(
            "a sleep just over the limit",
            ticks=40,
            setup=[["renew", A]],
            at_ticks=[sleep(5, FROZEN_GAP_SECONDS - CHECK_INTERVAL_SECONDS + 0.5)],
        ),
        world(
            "an interval of one second",
            ticks=80,
            setup=[["renew", A]],
            interval=1.0,
        ),
        world(
            "an interval of ten seconds",
            ticks=20,
            setup=[["renew", A]],
            interval=10.0,
        ),
        world(
            "a short lease time",
            ticks=30,
            setup=[["renew", A]],
            at_ticks=renewals(A, 2, 30),
            ttl=5.0,
        ),
        world(
            "two holders and one release",
            ticks=120,
            setup=[["renew", A], ["renew", B]],
            at_ticks=[*renewals(B, 5, 100), [4, ["release", A]]],
        ),
    ]


def random_world(rng: random.Random, index: int) -> dict[str, Any]:
    pool = [f"holder-{n:04d}" for n in range(rng.choice([1, 2, 3, 4]))]
    ticks = rng.randint(10, 160)
    actions: list[Step] = []
    for _ in range(rng.randint(0, 14)):
        tick = rng.randint(1, ticks)
        roll = rng.random()
        if roll < 0.45:
            actions.append([tick, ["renew", rng.choice(pool)]])
        elif roll < 0.65:
            actions.append([tick, ["release", rng.choice(pool)]])
        else:
            seconds = rng.choice([1.0, 8.0, 12.5, 13.0, 14.0, 60.0, 3600.0])
            actions.append([tick, ["sleep", seconds]])
    setup = [["renew", rng.choice(pool)] for _ in range(rng.randint(0, 3))]
    on_call: dict[str, list[Step]] = {}
    for number in range(1, rng.randint(1, 4)):
        if rng.random() < 0.6:
            on_call[str(number)] = [["renew", rng.choice(pool)]]
    answers = [
        rng.choice(["none", "true", "false", "false"]) for _ in range(rng.randint(0, 4))
    ]
    return world(
        f"random {index}",
        ticks=ticks,
        setup=setup,
        at_ticks=sorted(actions, key=lambda entry: entry[0]),
        answers=answers,
        on_call=on_call,
        interval=rng.choice([2.0, 2.0, 2.0, 1.0, 0.5, 5.0]),
        ttl=rng.choice([30.0, 30.0, 10.0, 2.5]),
        start=rng.choice([0.0, 1000.0, 5000.5]),
    )


rng = random.Random(1801)
books = hand_books()
books.extend(random_book(rng, index) for index in range(240))
worlds = hand_worlds()
worlds.extend(random_world(rng, index) for index in range(160))

data: dict[str, Any] = {
    "constants": {
        "max_leases": MAX_LEASES,
        "check_interval": CHECK_INTERVAL_SECONDS,
        "frozen_gap": FROZEN_GAP_SECONDS,
        "ttl": WEB_UI_LEASE_TTL_SECONDS,
        "exit_grace": WEB_UI_EXIT_GRACE_SECONDS,
        "startup_grace": WEB_UI_STARTUP_GRACE_SECONDS,
        "holder_pattern": HOLDER_PATTERN.pattern,
    },
    "holders": holder_cases(),
    "books": [{"spec": spec, "answers": run_book(spec)} for spec in books],
    "watches": [run_world(spec) for spec in worlds],
}
write_vectors("service_web_lease", data)
