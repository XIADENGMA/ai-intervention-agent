"""Record vectors for the settings checks and for the web, sound and system channels.

The runtime `NotificationConfig` of `notification_manager.py` validates each value that is set.
The web and sound channels write data for the page into the event's metadata. The system channel
calls `plyer`; the recorder replaces the call with a function that records its arguments.
"""

from __future__ import annotations

import copy
import itertools
import logging
import random
from typing import Any
from unittest import mock

from _notify import make_event, python_config, section_of
from _util import write_vectors

from ai_intervention_agent.notification_models import NotificationType
from ai_intervention_agent.notification_providers import (
    SoundNotificationProvider,
    SystemNotificationProvider,
    WebNotificationProvider,
    create_notification_providers,
)

logging.disable(logging.CRITICAL)

TIMESTAMP = 1700000000.5

rng = random.Random(7)
data: dict[str, Any] = {}

# --- settings -------------------------------------------------------------------------------

EDGES: dict[str, list[Any]] = {
    "retry_count": [-5, 0, 1, 3, 10, 11, 99, 1000],
    "retry_delay": [-1, 0, 2, 60, 61, 1000],
    "bark_timeout": [-3, 0, 1, 10, 300, 301, 99999],
    "sound_volume": [-10, 0, 1, 7, 33, 50, 80, 99, 100, 101, 250],
    "web_timeout": [-5, 0, 1, 5000, 600000, 700000],
    "bark_url": [
        "",
        "https://api.day.app",
        " https://api.day.app/ ",
        "\n\thttp://x\n",
        "ftp://x",
        "api.day.app",
        "\u3000HTTPS://X\u3000",
        "x y",
    ],
    "bark_device_key": ["", "abc", " abc ", "\nabc\t", "\u3000k\u3000", "a b"],
    "bark_icon": ["", " https://x/i.png ", "\ti\n"],
    "bark_action": [
        "none",
        "url",
        "copy",
        " url ",
        "COPY",
        "None",
        "HTTP://x/y",
        " https://a.b/{task_id} ",
        "ftp://x",
        "",
        "bogus",
        "url\n",
        "http",
        "https:/x",
        "\u3000copy\u3000",
        "Url",
    ],
    "bark_level": [
        "default",
        "active",
        "timeSensitive",
        "passive",
        "critical",
        "CRITICAL",
        " critical ",
        "bogus",
        "",
        "timesensitive",
    ],
    "bark_volume": [-1, 0, 5, 10, 11, 100],
    "bark_sound": ["", " alarm ", "alarm.caf", "a b", "x" * 200],
    "bark_call": [True, False],
    "bark_group": ["", " g ", "x" * 150, "line\nbreak", "é" * 120],
    "bark_is_archive": ["default", "always", "never", "ALWAYS", "1", "0", "bogus", ""],
    "bark_ttl": [-5, 0, 1, 3600, 31536000, 31536001, 10**10],
    "bark_subtitle": ["", " s ", "y" * 150, "a\tb"],
    "bark_image": ["", " https://x/y.png ", "x" * 2100, "javascript:alert(1)"],
    "bark_markdown": [True, False],
    "bark_retract": [True, False],
    "bark_enabled": [True, False],
    "enabled": [True, False],
    "web_icon": ["default", "", "icon.png"],
    "sound_file": ["default", "deng", "other", ""],
}

settings_cases: list[dict[str, Any]] = []


def add_settings_case(section: dict[str, Any]) -> None:
    settings_cases.append({"in": section, "out": section_of(python_config(section))})


add_settings_case({})
for name, values in EDGES.items():
    for value in values:
        add_settings_case({name: value})
names = list(EDGES)
for _ in range(500):
    chosen = rng.sample(names, rng.randint(2, 7))
    add_settings_case({name: rng.choice(EDGES[name]) for name in chosen})
data["settings"] = settings_cases

# --- web and sound ---------------------------------------------------------------------------

TEXTS = [
    "Title",
    "New task",
    "",
    " ",
    "\t\n",
    "\u3000",
    "\x1c",
    "\xa0x\xa0",
    "  padded  ",
    "中文 😀",
    "line1\nline2",
    "x" * 300,
]
METADATA: list[dict[str, Any]] = [
    {},
    {"task_id": "7"},
    {
        "task_id": "7",
        "base_url": "http://h",
        "n": 1,
        "f": 2.5,
        "ok": True,
        "none": None,
    },
    {"nested": {"a": [1, 2.5, None, True, {"b": "c"}]}},
    {"web_notification_data": {"id": "old", "metadata": {}}},
    {"sound_notification_data": {"id": "old"}, "web_notification_data": 1},
    {"é": "中", "": ""},
]
events: list[dict[str, Any]] = []
for _ in range(60):
    events.append(
        {
            "id": rng.choice(["e1", "notification_1_abcdef12", "", "é"]),
            "title": rng.choice(TEXTS),
            "message": rng.choice(TEXTS),
            "metadata": rng.choice(METADATA),
            "timestamp": rng.choice([TIMESTAMP, 0.0, 1.5e9, 1700000000.123456, 1e-05]),
        }
    )
events.append(
    {"id": "ok", "title": "T", "message": "M", "metadata": {}, "timestamp": TIMESTAMP}
)


def run_sends(
    provider: Any, fields: dict[str, Any], repeat: int
) -> list[dict[str, Any]]:
    event = make_event(fields)
    steps: list[dict[str, Any]] = []
    for _ in range(repeat):
        ok = provider.send(event)
        steps.append({"ok": ok, "metadata": copy.deepcopy(event.metadata)})
    return steps


web_cases: list[dict[str, Any]] = []
for index in range(300):
    section = {
        "web_icon": rng.choice(EDGES["web_icon"]),
        "web_timeout": rng.choice(EDGES["web_timeout"]),
        "auto_request_permission": rng.choice([True, False]),
        "mobile_optimized": rng.choice([True, False]),
        "mobile_vibrate": rng.choice([True, False]),
    }
    fields = rng.choice(events)
    provider = WebNotificationProvider(python_config(section))
    repeat = 2 if index % 5 == 0 else 1
    web_cases.append(
        {
            "config": section,
            "event": fields,
            "steps": run_sends(provider, fields, repeat),
        }
    )
data["web"] = web_cases

sound_cases: list[dict[str, Any]] = []
for index in range(300):
    section = {
        "sound_mute": rng.choice([True, False, False]),
        "sound_file": rng.choice(EDGES["sound_file"]),
        "sound_volume": rng.choice(EDGES["sound_volume"]),
    }
    fields = rng.choice(events)
    provider = SoundNotificationProvider(python_config(section))
    repeat = 2 if index % 5 == 0 else 1
    sound_cases.append(
        {
            "config": section,
            "event": fields,
            "steps": run_sends(provider, fields, repeat),
        }
    )
data["sound"] = sound_cases

# --- web clients -----------------------------------------------------------------------------

client_runs: list[list[dict[str, Any]]] = []
clock = [1000.0]


def fake_time() -> float:
    return clock[0]


for _ in range(20):
    provider = WebNotificationProvider(python_config({}))
    clock[0] = 1000.0
    steps: list[dict[str, Any]] = []
    with mock.patch("time.time", side_effect=fake_time):
        for _ in range(rng.randint(2, 12)):
            clock[0] += rng.choice([0.5, 1.0, 3.25])
            client_id = rng.choice(["a", "b", "c", "é"])
            if rng.random() < 0.6:
                info = rng.choice([{}, {"ua": "x"}, {"n": 1, "nested": {"k": [1, 2]}}])
                provider.register_client(client_id, info)
                steps.append(
                    {"op": "register", "id": client_id, "info": info, "now": clock[0]}
                )
            else:
                provider.unregister_client(client_id)
                steps.append({"op": "unregister", "id": client_id, "now": clock[0]})
            steps[-1]["clients"] = {
                key: dict(value) for key, value in provider.web_clients.items()
            }
    client_runs.append(steps)
data["clients"] = client_runs

# --- system ----------------------------------------------------------------------------------


class Boom(Exception):
    pass


def system_run(mode: str, fields: dict[str, Any]) -> dict[str, Any]:
    provider = SystemNotificationProvider(python_config({}))
    calls: list[dict[str, Any]] = []

    def fake_notify(**kwargs: Any) -> None:
        calls.append(kwargs)
        if mode == "raise":
            raise Boom("no service")

    if mode == "unsupported":
        provider.supported = False
        provider._notify = None
    elif mode == "no_handle":
        provider.supported = True
        provider._notify = None
    else:
        provider.supported = True
        provider._notify = fake_notify
    ok = provider.send(make_event(fields))
    return {"ok": ok, "calls": calls}


system_cases: list[dict[str, Any]] = []
for mode in ["ok", "ok", "ok", "raise", "unsupported", "no_handle"]:
    for fields in events[:20]:
        system_cases.append({"mode": mode, "event": fields, **system_run(mode, fields)})
data["system"] = system_cases

# --- factory ---------------------------------------------------------------------------------

# Whether the system channel is created depends on `plyer` in the environment of the recorder,
# so only the other three are recorded.
factory_cases: list[dict[str, Any]] = []
for web, sound, bark, system in itertools.product([True, False], repeat=4):
    section = {
        "web_enabled": web,
        "sound_enabled": sound,
        "bark_enabled": bark,
        "system_enabled": system,
    }
    created = create_notification_providers(python_config(section))
    factory_cases.append(
        {
            "in": section,
            "types": [
                kind.value for kind in created if kind is not NotificationType.SYSTEM
            ],
        }
    )
data["factory"] = factory_cases

write_vectors("notify_providers", data)
