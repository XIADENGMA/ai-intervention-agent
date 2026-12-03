"""Record vectors for `POST /api/system/notifications/test` (`web::routes::notify::system_test`).

The recorder runs the real Flask route through a test client. The notification manager is
replaced by one that records what it is asked, and the clock of the route is fixed, so nothing
is sent and the default text is the same on every run. Sets:

- `route`: one request per case. A case gives a body, headers and the state of the manager: the
  settings that the route reads and the id that `send_notification` returns. The output has the
  answer, the arguments of `send_notification`, and how often the settings were read from the
  file again.
- `raw`: bodies that are no JSON object, and bodies sent with a content type that is not JSON.
  The route reads each of them as an empty object. The manager has the global switch off, so
  the answer is the refusal, or the 400 for a provider that is read from a JSON object. Nothing
  could be sent.

Decision D1 is left out on purpose: no case holds `NaN`, `Infinity` or an integer over 64 bits.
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

from _notify_send import FIXED_NOW, make_client, post  # noqa: E402

from ai_intervention_agent.web_ui_routes import notification  # noqa: E402

PATH = "/api/system/notifications/test"

ABSENT: Any = object()

NOW_TEXT = "2023-11-14 22:13:20"
TIME_FORMAT = "%Y-%m-%d %H:%M:%S"


def fake_strftime(fmt: str) -> str:
    assert fmt == TIME_FORMAT, fmt
    return NOW_TEXT


FIXED_TIME = SimpleNamespace(time=lambda: FIXED_NOW, strftime=fake_strftime)

MANAGER: dict[str, Any] = {
    "enabled": True,
    "bark_enabled": True,
    "web_enabled": False,
    "sound_enabled": False,
    "sound_mute": False,
    "system_enabled": False,
    "event_id": "evt-1",
}
FLAGS = ["bark_enabled", "web_enabled", "sound_enabled", "sound_mute", "system_enabled"]

CHANNELS: list[Any] = [
    ABSENT,
    "all",
    "bark",
    "web",
    "sound",
    "system",
    "ALL",
    " Bark ",
    "WEB\n",
    "\u00a0sound\u00a0",
    "\u2003system\u3000",
]

BAD_PROVIDERS: list[Any] = [
    "x",
    "weibo",
    "bark,web",
    "all bark",
    "all.",
    "ａｌｌ",
    "ＢＡＲＫ",
    "İ",
    "İBARK",
    "ΑΣ",
    "ß",
    "'",
    '"',
    "a'b",
    'a"b',
    "a'b\"c",
    "日本語",
    "emoji 😀",
    "\u0000",
    "back\\slash",
    "new\nline",
    "tab\tinside",
    "0",
    "False",
    "None",
    5,
    -1,
    1.5,
    True,
    ["bark"],
    ["all"],
    [1, "a"],
    {"a": 1},
    {"bark": True},
    "x" * 300,
]
FALSY_PROVIDERS: list[Any] = [None, "", 0, 0.0, False, [], {}, "   "]

TEXTS: list[Any] = [
    ABSENT,
    None,
    "",
    "   ",
    "x",
    " x ",
    "multi\nline",
    "\u00a0y\u00a0",
    "\n",
    0,
    False,
    [],
    5,
    1.5,
    True,
    [1, "a"],
    {"a": None},
    "x" * 500,
    "日本語 😀",
    'it\'s "quoted"',
]

LANGUAGES: list[str | None] = [None, "zh-CN", "en", "fr", ""]

RAW_BODIES: list[tuple[str, bytes]] = [
    ("empty", b""),
    ("blank", b"  "),
    ("array", b"[]"),
    ("array with a provider", b'[{"provider": "bark"}]'),
    ("null", b"null"),
    ("number", b"5"),
    ("string", b'"bark"'),
    ("open brace", b"{"),
    ("trailing comma", b'{"provider": "bark",}'),
    ("two documents", b'{"provider":"bark"}{"provider":"web"}'),
    ("invalid utf-8", b'{"provider": "\xff"}'),
    ("deep", b"[" * 40 + b"]" * 40),
    ("empty object", b"{}"),
    ("bad provider", b'{"provider": "zzz"}'),
    ("good provider", b'{"provider": "bark"}'),
]


class FakeManager:
    """Takes the place of the notification manager and records what the route asks of it."""

    def __init__(self, state: dict[str, Any]) -> None:
        self.config = SimpleNamespace(
            **{key: value for key, value in state.items() if key != "event_id"}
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
                "types": [kind.value for kind in arguments["types"]],
                "metadata": copy.deepcopy(arguments["metadata"]),
                "priority": arguments["priority"],
            }
        )
        return self.event_id


def body_of(**fields: Any) -> dict[str, Any]:
    return {key: value for key, value in fields.items() if value is not ABSENT}


def case(body: Any, lang: str | None = None, /, **manager: Any) -> dict[str, Any]:
    entry: dict[str, Any] = {"body": body}
    if lang is not None:
        entry["headers"] = {"Accept-Language": lang}
    if manager:
        entry["manager"] = manager
    return entry


def run(client: Any, entry: dict[str, Any]) -> tuple[dict[str, Any], FakeManager]:
    manager = FakeManager({**MANAGER, **entry.get("manager", {})})
    with (
        mock.patch.object(notification, "notification_manager", manager),
        mock.patch.object(notification, "time", FIXED_TIME),
    ):
        answer = post(client, PATH, entry)
    return answer, manager


def run_route(client: Any, entry: dict[str, Any]) -> dict[str, Any]:
    answer, manager = run(client, entry)
    return {**answer, "refreshes": manager.refreshes, "sent": manager.sent}


def run_raw(client: Any, entry: dict[str, Any]) -> dict[str, Any]:
    answer, manager = run(client, entry)
    assert not manager.sent, entry
    return answer


def flag_sets() -> list[dict[str, bool]]:
    return [
        dict(zip(FLAGS, values, strict=True))
        for values in itertools.product([True, False], repeat=len(FLAGS))
    ]


def route_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for channel, flags in itertools.product(CHANNELS, flag_sets()):
        cases.append(case(body_of(provider=channel), **flags))
    for channel in CHANNELS:
        for flags in [
            dict.fromkeys(FLAGS, True),
            dict.fromkeys(FLAGS, False),
            {"bark_enabled": True},
        ]:
            cases.append(case(body_of(provider=channel), enabled=False, **flags))
    for provider in BAD_PROVIDERS + FALSY_PROVIDERS:
        cases.append(case({"provider": provider}))
        cases.append(case({"provider": provider}, enabled=False))
    for text in tricky_strings(11, 24, 8):
        cases.append(case({"provider": text}))
        cases.append(case({"provider": text.strip().lower() or "bark"}))
    for title, message in itertools.product(TEXTS, TEXTS):
        cases.append(case(body_of(provider="bark", title=title, message=message)))
    for text in tricky_strings(13, 16, 12):
        cases.append(case({"provider": "web", "title": text, "message": text}))
    for event_id in ["evt-1", "", None, "a" * 300, "é", " "]:
        cases.append(case({"provider": "bark"}, event_id=event_id))
        cases.append(case({}, web_enabled=True, event_id=event_id))
    for lang in LANGUAGES:
        cases.append(case({}, lang))
        cases.append(case({"provider": "zzz"}, lang))
        cases.append(case({}, lang, enabled=False))
        cases.append(case({}, lang, bark_enabled=False))
    cases.append(case({"other": 1, "provider": "bark", "extra": [1]}))
    cases.append(case({"Provider": "web"}))
    cases.append(case({"provider": "bark", "provider ": "web"}))
    for _ in range(120):
        body = body_of(
            provider=rng.choice(CHANNELS + BAD_PROVIDERS + FALSY_PROVIDERS),
            title=rng.choice(TEXTS),
            message=rng.choice(TEXTS),
        )
        keys = list(body)
        rng.shuffle(keys)
        manager: dict[str, Any] = {
            flag: rng.random() < 0.5 for flag in rng.sample(FLAGS, rng.randint(0, 5))
        }
        if rng.random() < 0.2:
            manager["enabled"] = False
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
        "application/json; charset=utf-8",
        "application/vnd.api+json",
    ]
    for (name, data), content_type in itertools.product(RAW_BODIES, types):
        entry: dict[str, Any] = {
            "name": name,
            "raw_b64": base64.b64encode(data).decode("ascii"),
            "manager": {"enabled": False},
        }
        if content_type is not None:
            entry["content_type"] = content_type
        cases.append(entry)
    return cases


def main() -> None:
    rng = random.Random(20260606)
    client = make_client(19796)
    route = [
        {"in": entry, "out": run_route(client, entry)} for entry in route_cases(rng)
    ]
    raw = [{"in": entry, "out": run_raw(client, entry)} for entry in raw_cases()]
    write_vectors("notify_send_system_test", {"route": route, "raw": raw})


if __name__ == "__main__":
    main()
