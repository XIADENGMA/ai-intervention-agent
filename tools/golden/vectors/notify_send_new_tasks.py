"""Record vectors for `POST /api/notify-new-tasks` (`web::routes::notify::new_tasks`).

The recorder runs the real Flask route through a test client. The notification manager is
replaced by one that records what it is asked, so no push is sent. Sets:

- `route`: one request per case. A case gives a body, headers and the state of the manager: the
  three settings that the route reads and the id that `send_notification` returns. The output
  has the answer, the arguments of `send_notification`, and how often the settings were read
  from the file again.
- `raw`: bodies that are not a JSON object. The route turns them away before it looks at the
  manager.
- `huge`: counts too big for 64 bits, which a vector cannot hold as integers. The output has the
  text of the push and the digits of the count.

Decision D1 is left out on purpose: no case holds `NaN`, `Infinity` or an integer over 64 bits.
A float of any size is fine, because a JSON float is a float to both sides.
"""

from __future__ import annotations

import base64
import copy
import itertools
import random
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from _notify_send import make_client, post  # noqa: E402

from ai_intervention_agent.web_ui_routes import notification  # noqa: E402

PATH = "/api/notify-new-tasks"

ABSENT: Any = object()

MANAGER: dict[str, Any] = {
    "enabled": True,
    "bark_enabled": True,
    "bark_device_key": "key",
    "event_id": "evt-1",
}

COUNTS: list[Any] = [
    ABSENT,
    0,
    1,
    2,
    3,
    49,
    50,
    51,
    1000,
    2**31,
    2**53 + 1,
    2**63 - 1,
    2**64 - 1,
    -1,
    -7,
    -(2**63),
    0.0,
    -0.0,
    0.4,
    0.5,
    0.99,
    1.0,
    1.5,
    1.99,
    2.0,
    2.5,
    1e3,
    1e10,
    1e18,
    1e19,
    -0.5,
    -1.5,
    -1e10,
    True,
    False,
    "3",
    "",
    "abc",
    None,
    [],
    [3],
    {},
    {"n": 3},
]
SHORT_COUNTS: list[Any] = [ABSENT, 0, 1, 2]

SHORT_IDS: list[Any] = [ABSENT, [], ["task-1"], ["a", "b"]]

ID_LISTS: list[Any] = [
    ABSENT,
    [],
    ["a"],
    ["a", "b"],
    ["a", "b", "c"],
    [""],
    [None],
    ["", None],
    [None, "x"],
    ["x", ""],
    [" "],
    [7],
    [0],
    [-3],
    [1.5],
    [1.0],
    [-0.0],
    [0.1],
    [1e16],
    [1e22],
    [1e-7],
    [100000.0],
    [123456789.123456789],
    [True],
    [False],
    [[]],
    [[1, "x"]],
    [{}],
    [{"k": None}],
    [{"名": "é", "q'": 'a"b'}],
    [[None, True, 1.5, "it's"]],
    ["it's"],
    ['say "hi"'],
    ["both ' and \""],
    ["line\nbreak"],
    ["tab\there"],
    ["emoji 😀"],
    ["日本語"],
    ["back\\slash"],
    ["\u0000"],
    ["\u2028"],
    ["x" * 199],
    ["x" * 200],
    ["x" * 201],
    ["é" * 250],
    ["😀" * 250],
    ["日" * 200],
    ["日" * 201],
    ["x" * 150 + "é" * 100],
    [str(n) for n in range(49)],
    [str(n) for n in range(50)],
    [str(n) for n in range(51)],
    [str(n) for n in range(60)],
    [None] * 49 + ["kept", "late"],
    [None] * 50 + ["never"],
    [""] * 50 + ["never"],
    [0] * 50 + ["never"],
    "abc",
    "",
    5,
    0,
    1.5,
    True,
    False,
    None,
    {},
    {"a": 1},
    {"0": "a"},
]

LEGACY_PAIRS: list[tuple[Any, Any]] = [
    (ABSENT, ["old"]),
    (["new"], ["old"]),
    (None, ["old"]),
    ([], ["old"]),
    ("x", ["old"]),
    ({}, ["old"]),
    (0, ["old"]),
    (False, ["old"]),
    (ABSENT, None),
    (ABSENT, "x"),
    (ABSENT, {}),
    (ABSENT, [None, "a", ""]),
    (ABSENT, ["a"] * 60),
    ([None], ["old"]),
]

LANGUAGES: list[str | None] = [
    None,
    "zh-CN",
    "zh-TW",
    "en",
    "fr",
    "zh-CN,en;q=0.5",
    "en;q=0, zh-TW",
    "xx",
    "",
]

HUGE_COUNTS: list[float] = [
    2.0**64,
    1.5e20,
    1e30,
    1.2345e37,
    9.99e37,
    1e38,
    1.0000000000000001e38,
    1e39,
    5e100,
    1e300,
    1.7976931348623157e308,
    -1e20,
    -1e300,
]

RAW_BODIES: list[tuple[str, bytes]] = [
    ("empty", b""),
    ("blank", b"  "),
    ("array", b"[]"),
    ("array of objects", b'[{"count": 1}]'),
    ("null", b"null"),
    ("number", b"5"),
    ("string", b'"text"'),
    ("true", b"true"),
    ("open brace", b"{"),
    ("trailing comma", b'{"count": 1,}'),
    ("two documents", b'{"count":1}{"count":2}'),
    ("invalid utf-8", b'{"taskIds": ["\xff"]}'),
    ("deep", b"[" * 40 + b"]" * 40),
    ("empty object", b"{}"),
]


class FakeManager:
    """Takes the place of the notification manager and records what the route asks of it."""

    def __init__(self, state: dict[str, Any]) -> None:
        self.config = SimpleNamespace(
            enabled=state["enabled"],
            bark_enabled=state["bark_enabled"],
            bark_device_key=state["bark_device_key"],
        )
        self.event_id = state["event_id"]
        self.refreshes = 0
        self.sent: list[dict[str, Any]] = []

    def refresh_config_from_file(self) -> None:
        self.refreshes += 1

    def send_notification(self, **arguments: Any) -> Any:
        self.sent.append(
            {
                "arguments": sorted(arguments),
                "title": arguments["title"],
                "message": arguments["message"],
                "trigger": arguments["trigger"].value,
                "types": [kind.value for kind in arguments["types"]],
                "metadata": copy.deepcopy(arguments["metadata"]),
                "priority": arguments["priority"],
            }
        )
        return self.event_id


def body_of(**fields: Any) -> dict[str, Any]:
    return {key: value for key, value in fields.items() if value is not ABSENT}


def case(body: Any, lang: str | None = None, **manager: Any) -> dict[str, Any]:
    entry: dict[str, Any] = {"body": body}
    if lang is not None:
        entry["headers"] = {"Accept-Language": lang}
    if manager:
        entry["manager"] = manager
    return entry


def run_with_manager(
    client: Any, entry: dict[str, Any]
) -> tuple[dict[str, Any], FakeManager]:
    manager = FakeManager({**MANAGER, **entry.get("manager", {})})
    with mock.patch.object(notification, "notification_manager", manager):
        answer = post(client, PATH, entry)
    return answer, manager


def run_route(client: Any, entry: dict[str, Any]) -> dict[str, Any]:
    answer, manager = run_with_manager(client, entry)
    for sent in manager.sent:
        assert -(2**63) <= sent["metadata"]["count"] < 2**64, entry
    return {**answer, "refreshes": manager.refreshes, "sent": manager.sent}


def run_raw(client: Any, entry: dict[str, Any]) -> dict[str, Any]:
    answer, manager = run_with_manager(client, entry)
    assert not manager.sent and manager.refreshes == 0, entry
    return answer


def run_huge(client: Any, entry: dict[str, Any]) -> dict[str, Any]:
    _, manager = run_with_manager(client, entry)
    if not manager.sent:
        return {"sent": False, "message": None, "count_text": None}
    sent = manager.sent[0]
    return {
        "sent": True,
        "message": sent["message"],
        "count_text": str(sent["metadata"]["count"]),
    }


def route_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for count, ids in itertools.product(COUNTS, SHORT_IDS):
        cases.append(case(body_of(count=count, taskIds=ids)))
    for ids, count in itertools.product(ID_LISTS, SHORT_COUNTS):
        cases.append(case(body_of(count=count, taskIds=ids)))
    for ids in ID_LISTS:
        cases.append(case(body_of(task_ids=ids)))
    for (new, old), count in itertools.product(LEGACY_PAIRS, SHORT_COUNTS):
        cases.append(case(body_of(count=count, taskIds=new, task_ids=old)))
    for text in tricky_strings(7, 16, 10):
        cases.append(case({"taskIds": [text]}))
        cases.append(case({"taskIds": [text, "second"], "count": 1}))
        cases.append(case({"taskIds": ["first", text]}))

    good: dict[str, Any] = {"taskIds": ["t1"]}
    for enabled, bark_enabled, key, event_id in itertools.product(
        [True, False], [True, False], ["", "key", " "], ["evt-1", "", None]
    ):
        cases.append(
            case(
                good,
                enabled=enabled,
                bark_enabled=bark_enabled,
                bark_device_key=key,
                event_id=event_id,
            )
        )
    for enabled, bark_enabled in itertools.product([True, False], [True, False]):
        cases.append(case({}, enabled=enabled, bark_enabled=bark_enabled))
    for event_id in ["a" * 300, "é", "  ", "0"]:
        cases.append(case(good, event_id=event_id))

    for lang in LANGUAGES:
        cases.append(case({}, lang=lang))
        cases.append(case(good, lang=lang, enabled=False))
        cases.append(case(good, lang=lang, bark_enabled=False))
        cases.append(case(good, lang=lang, bark_device_key=""))
        cases.append(case(good, lang=lang, event_id=""))
        cases.append(case(good, lang=lang))

    for _ in range(150):
        body = body_of(
            count=rng.choice(COUNTS),
            taskIds=rng.choice(ID_LISTS),
            task_ids=rng.choice(ID_LISTS + [ABSENT] * 20),
        )
        if rng.random() < 0.2:
            body["other"] = rng.choice([1, "x", None, [1]])
        keys = list(body)
        rng.shuffle(keys)
        manager: dict[str, Any] = {}
        if rng.random() < 0.3:
            manager["enabled"] = rng.random() < 0.5
        if rng.random() < 0.3:
            manager["bark_enabled"] = rng.random() < 0.5
        if rng.random() < 0.3:
            manager["bark_device_key"] = rng.choice(["", "key"])
        if rng.random() < 0.2:
            manager["event_id"] = rng.choice(["", None, "evt-2"])
        cases.append(
            case({key: body[key] for key in keys}, rng.choice(LANGUAGES), **manager)
        )
    return cases


def raw_cases() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    types: list[str | None] = [
        "application/json",
        None,
        "text/plain",
        "application/x-www-form-urlencoded",
    ]
    for (name, data), content_type in itertools.product(RAW_BODIES, types):
        entry: dict[str, Any] = {
            "name": name,
            "raw_b64": base64.b64encode(data).decode("ascii"),
        }
        if content_type is not None:
            entry["content_type"] = content_type
        cases.append(entry)
    for lang in ["zh-CN", "zh-TW", "en"]:
        cases.append(
            {
                "name": "not json, in a language",
                "raw_b64": base64.b64encode(b"[]").decode("ascii"),
                "content_type": "application/json",
                "headers": {"Accept-Language": lang},
            }
        )
    return cases


def huge_cases() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for count in HUGE_COUNTS:
        cases.append(case({"count": count}))
        cases.append(case({"count": count, "taskIds": ["only"]}))
        cases.append(case({"count": count, "taskIds": ["a", "b"]}))
    return cases


def main() -> None:
    rng = random.Random(20260605)
    client = make_client(19795)
    route = [
        {"in": entry, "out": run_route(client, entry)} for entry in route_cases(rng)
    ]
    raw = [{"in": entry, "out": run_raw(client, entry)} for entry in raw_cases()]
    huge = [{"in": entry, "out": run_huge(client, entry)} for entry in huge_cases()]
    write_vectors("notify_send_new_tasks", {"route": route, "raw": raw, "huge": huge})


if __name__ == "__main__":
    main()
