"""Record vectors for `POST /api/test-bark` (`web::routes::notify::bark_test`).

The recorder runs the real Flask route through a test client. Sets:

- `stub`: what the route builds and what it answers, with the send itself replaced. A case
  gives a body, headers, the settings that the click link reads, and the verdict that the
  provider reports (`sent` and the metadata it writes into the event). The output has the
  settings object that the route hands to the provider, the event, and the answer. No request
  leaves the process.
- `raw`: bodies that are not a JSON object, and refusals that come before any send.
- `wire`: the route with the real Bark provider against a capture server. The capture server
  logs each request (method, target, a fixed set of headers, body) and answers as the case
  scripts it. The output has the answer and the log.
- `slow`: the cases that take seconds: a refused connection with the waits that were slept
  between the tries, and a server that answers after the timeout of the route.

A case writes `@BASE@` for the address of its capture server and `@DEAD@` for an address where
nothing listens. The logs hold the markers again, so that they do not depend on the port.

A case may set `process_timeout`, the `bark_timeout` that the saved settings would hold. The
Python route never reads the saved settings of the process, so the recorder ignores the field.
The replay sets it, to prove that the Rust route ignores it too.

Decision D1 is left out on purpose: the cases hold no number that is not finite and no integer
over 64 bits.
"""

from __future__ import annotations

import base64
import copy
import http.server
import random
import socket
import sys
import threading
import time
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from _notify_send import (  # noqa: E402
    FIXED_NOW,
    make_client,
    post,
    with_settings,
)
from httpcore._backends.sync import SyncBackend  # noqa: E402

from ai_intervention_agent import bark_options  # noqa: E402
from ai_intervention_agent.notification_providers import (  # noqa: E402
    BarkNotificationProvider,
)
from ai_intervention_agent.web_ui_routes import notification  # noqa: E402

PATH = "/api/test-bark"
KEY = "KEY123"
CONFIG_KEYS = [
    "bark_enabled",
    "bark_url",
    "bark_device_key",
    "bark_icon",
    "bark_action",
    "bark_url_template",
    *bark_options.BARK_OPTION_NORMALIZERS,
]
LOGGED_HEADERS = [
    "host",
    "content-type",
    "user-agent",
    "content-length",
    "authorization",
]
FIXED_TIME = SimpleNamespace(time=lambda: FIXED_NOW)

NOT_TEXT: list[Any] = [None, True, False, 0, 1, 1.5, [], ["a"], {}, {"a": 1}]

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

SETTINGS_POOL: list[dict[str, Any]] = [
    {},
    {"external_base_url": "https://aiia.example.com"},
    {"external_base_url": " https://aiia.example.com// "},
    {"external_base_url": "http://10.0.0.5:9000/"},
    {"external_base_url": "HTTP://aiia.example.com"},
    {"external_base_url": "aiia.example.com"},
    {"bind_interface": "0.0.0.0"},
    {"bind_interface": "0.0.0.0", "mdns_enabled": False},
    {"bind_interface": "0.0.0.0", "mdns_hostname": "box"},
    {"bind_interface": "192.168.1.9", "mdns_enabled": False, "port": 9001},
    {
        "bind_interface": "192.168.1.9",
        "mdns_enabled": True,
        "mdns_hostname": "my.local",
    },
    {"bind_interface": ""},
]
PUBLIC_SETTINGS = {"external_base_url": "https://aiia.example.com"}

URLS: list[Any] = [
    "https://api.day.app/push",
    "https://api.day.app",
    "https://api.day.app/",
    " https://api.day.app/push\n",
    "HTTPS://API.DAY.APP/push",
    "http://bark.local:8080/push",
    "ftp://bark.example/push",
    "bark.example/push",
    "",
    "   ",
    "http://",
    "https://x y/push",
    None,
    "https://user:pw@bark.example/push",
    "\u4e2d\u6587",
]
KEYS: list[Any] = [
    KEY,
    " key ",
    "k" * 40,
    "\u4e2d\u6587key",
    "a/b?c=d",
    "a b",
    "\t",
    "",
    "   ",
    "\u00a0",
    "\u3000",
    "\x1c",
    None,
]
ICONS: list[Any] = [
    "",
    " https://img.example/i.png ",
    "https://img.example/i.png?x=1&y=2",
    "x",
    "\u4e2d",
    None,
]
ACTIONS: list[Any] = [
    "none",
    "url",
    "copy",
    "URL",
    " url ",
    "Copy",
    "https://example.com/open",
    "HTTPS://Example.com/x y",
    "http://127.0.0.1:8080/x",
    "http://localhost/x",
    "http://[::1]/x",
    "ftp://x",
    "unknown",
    "",
    "   ",
    None,
]
TEMPLATES: list[Any] = [
    "{base_url}/?task_id={task_id}",
    "",
    "   ",
    "{base_url}/open",
    "{base_url}/?task_id={task_id}&e={event_id}",
    "{task_id}",
    "https://t.example/{task_id}",
    "https://t.example/?aiia_test=0",
    "https://t.example/?a=1&aiia_test=1",
    "https://t.example/#frag",
    "?",
    "{bad}",
    "{base_url",
    "{0}",
    "{base_url!r}",
    "x " * 30,
    5,
    0,
    1.5,
    True,
    False,
    [],
    [1],
    {},
    {"a": 1},
    None,
]

LEVELS = ["default", "active", "timeSensitive", "passive", "critical"]
OPTION_VALUES: dict[str, list[Any]] = {
    "bark_level": [
        *LEVELS,
        "CRITICAL",
        "  Active ",
        "timesensitive",
        "",
        "  ",
        "urgent",
        3,
        True,
        None,
        [],
        1.5,
    ],
    "bark_volume": [
        0,
        1,
        5,
        10,
        11,
        -1,
        3.7,
        "7",
        " 8 ",
        "abc",
        "",
        True,
        None,
        [],
        1e30,
        "1e2",
        "nan",
        "inf",
    ],
    "bark_sound": [
        "",
        "minuet",
        "a.b-c_d",
        " bell ",
        "-bad",
        "x" * 64,
        "x" * 65,
        "\u4e2d\u6587",
        5,
        None,
        True,
        [],
    ],
    "bark_call": [True, False, 1, 0, "true", "no", "maybe", 2.5, None, [], {}, " ON "],
    "bark_group": [
        "",
        "team",
        " a  b ",
        "x" * 101,
        "\u4e2d" * 101,
        "line\nbreak",
        "tab\there",
        12,
        None,
        True,
        [],
    ],
    "bark_is_archive": [
        "default",
        "always",
        "never",
        "ALWAYS",
        "yes",
        "off",
        "1",
        "maybe",
        True,
        False,
        1,
        0,
        2,
        None,
        [],
        "",
    ],
    "bark_ttl": [
        0,
        60,
        31536000,
        31536001,
        -5,
        3.9,
        "120",
        "abc",
        "",
        True,
        None,
        [],
        1e30,
    ],
    "bark_subtitle": ["", "sub", "x" * 150, "a\tb", "\u4e2d" * 150, None, 5, True, []],
    "bark_image": [
        "",
        "https://img.example/a.png",
        "http://x/y",
        "ftp://x/y",
        "https://a b",
        "https://" + "x" * 2041,
        " https://x/y ",
        5,
        None,
        True,
        [],
    ],
    "bark_markdown": [True, False, 1, 0, "yes", "off", "maybe", None, [], {}],
    "bark_retract": [True, False, 1, 0, "yes", "off", "maybe", None, [], {}],
}
# The values that a Bark option reads without complaint, for the cases that must reach the wire.
WIRE_OPTION_VALUES: dict[str, list[Any]] = {
    "bark_level": [*LEVELS, "CRITICAL", "  Active ", ""],
    "bark_volume": [0, 1, 5, 10, 11, -1, 3.7, "7"],
    "bark_sound": ["", "minuet", "a.b-c_d", " bell "],
    "bark_call": [True, False, 1, "true", "no"],
    "bark_group": ["", "team", " a  b ", "x" * 101, "\u4e2d" * 101, "line\nbreak"],
    "bark_is_archive": ["default", "always", "never", "yes", "off", True, False],
    "bark_ttl": [0, 60, 31536000, 31536001, 3.9, "120"],
    "bark_subtitle": ["", "sub", "x" * 150, "a\tb"],
    "bark_image": ["", "https://img.example/a.png", " https://x/y "],
    "bark_markdown": [True, False, "yes"],
    "bark_retract": [True, False],
}

BARK_ERRORS: list[Any] = [
    {"status_code": 400, "detail": "bad request"},
    {"status_code": 500, "detail": "x" * 800},
    {"status_code": 500, "detail": "\u4e2d" * 800},
    {"status_code": 500, "detail": "x" * 299 + "\u4e2d" + "tail"},
    {"status_code": 404, "detail": ""},
    {"status_code": 0, "detail": "zero code"},
    {"status_code": None, "detail": "none code"},
    {"detail": "no code key"},
    {"status_code": 502},
    {"status_code": 401, "detail": "{'code': 401, 'message': 'x'}"},
    {"status_code": "403", "detail": "text code"},
    {"status_code": 418.5, "detail": "float code"},
    {"status_code": True, "detail": "bool code"},
    {"status_code": False, "detail": "false code"},
    {"status_code": 500, "detail": 12345},
    {"status_code": 500, "detail": ["a", 1]},
    {"status_code": 500, "detail": {"k": "v"}},
    {"status_code": 500, "detail": 0},
    {"status_code": 500, "detail": False},
    {"status_code": 500, "detail": 1.5},
    {"status_code": 500, "detail": None},
    {"status_code": 500, "detail": "multi\nline"},
    {"status_code": 500, "detail": " padded "},
    {"status_code": [1], "detail": "list code"},
    {},
    "just text",
    ["a"],
    5,
    True,
    None,
]


def valid_body(**over: Any) -> dict[str, Any]:
    body: dict[str, Any] = {
        "bark_device_key": KEY,
        "bark_url": "https://bark.example/push",
    }
    body.update(over)
    return body


def stub_case(
    body: dict[str, Any],
    *,
    lang: str | None = None,
    settings: dict[str, Any] | None = None,
    sent: bool = True,
    metadata: dict[str, Any] | None = None,
) -> dict[str, Any]:
    case: dict[str, Any] = {"body": body}
    if lang is not None:
        case["headers"] = {"Accept-Language": lang}
    if settings:
        case["settings"] = settings
    case["stub"] = {"sent": sent, "metadata": metadata or {}}
    return case


def run_stub(client: Any, case: dict[str, Any]) -> dict[str, Any]:
    seen: dict[str, Any] = {}

    def fake_send(self: Any, event: Any) -> bool:
        assert set(vars(self.config)) == set(CONFIG_KEYS), vars(self.config)
        seen["config"] = {key: getattr(self.config, key) for key in CONFIG_KEYS}
        seen["event"] = {
            "id": event.id,
            "title": event.title,
            "message": event.message,
            "trigger": event.trigger.value,
            "types": [kind.value for kind in event.types],
            "metadata": copy.deepcopy(event.metadata),
        }
        event.metadata.update(copy.deepcopy(case["stub"]["metadata"]))
        return bool(case["stub"]["sent"])

    with (
        mock.patch.object(BarkNotificationProvider, "send", fake_send),
        mock.patch.object(notification, "time", FIXED_TIME),
        with_settings(case.get("settings", {})),
    ):
        answer = post(client, PATH, case)
    return {
        "config": seen.get("config"),
        "event": seen.get("event"),
        **answer,
    }


def random_body(rng: random.Random) -> dict[str, Any]:
    body: dict[str, Any] = {
        "bark_device_key": rng.choice(KEYS[:7]),
        "bark_url": rng.choice(URLS),
        "bark_icon": rng.choice(ICONS),
        "bark_action": rng.choice(ACTIONS),
        "bark_url_template": rng.choice(TEMPLATES),
    }
    for key in rng.sample(sorted(OPTION_VALUES), rng.randint(0, 6)):
        body[key] = rng.choice(OPTION_VALUES[key])
    for key in list(body):
        if rng.random() < 0.15:
            del body[key]
    return body


def stub_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = [stub_case(valid_body())]
    for field in ["bark_url", "bark_device_key", "bark_icon", "bark_action"]:
        for value in NOT_TEXT:
            cases.append(stub_case(valid_body(**{field: value})))
    for value in KEYS:
        cases.append(stub_case(valid_body(bark_device_key=value)))
    cases.append(stub_case({"bark_url": "https://bark.example/push"}))
    cases.append(stub_case({}))
    for value in URLS:
        cases.append(stub_case(valid_body(bark_url=value)))
    cases.append(stub_case({"bark_device_key": KEY}))
    for value in ICONS:
        cases.append(stub_case(valid_body(bark_icon=value)))
    for key, values in OPTION_VALUES.items():
        for value in values:
            cases.append(stub_case(valid_body(**{key: value})))
    for action in ACTIONS:
        for template in TEMPLATES[:12]:
            cases.append(
                stub_case(
                    valid_body(bark_action=action, bark_url_template=template),
                    settings=PUBLIC_SETTINGS,
                )
            )
    for template in TEMPLATES:
        cases.append(stub_case(valid_body(bark_url_template=template)))
        cases.append(
            stub_case(valid_body(bark_url_template=template, bark_action="url"))
        )
    for settings in SETTINGS_POOL:
        cases.append(stub_case(valid_body(bark_action="url"), settings=settings))
    for lang in LANGUAGES:
        cases.append(stub_case(valid_body(), lang=lang))
        cases.append(stub_case(valid_body(bark_device_key=" "), lang=lang))
        cases.append(stub_case(valid_body(bark_url=5), lang=lang))
        cases.append(stub_case(valid_body(bark_volume="abc"), lang=lang))
        cases.append(
            stub_case(
                valid_body(bark_volume="abc", bark_url=[], bark_level=3), lang=lang
            )
        )
        for error in BARK_ERRORS[:3]:
            cases.append(
                stub_case(
                    valid_body(), lang=lang, sent=False, metadata={"bark_error": error}
                )
            )
        cases.append(stub_case(valid_body(), lang=lang, sent=False))
    for error in BARK_ERRORS:
        cases.append(
            stub_case(valid_body(), sent=False, metadata={"bark_error": error})
        )
        cases.append(
            stub_case(
                valid_body(), lang="zh-CN", sent=False, metadata={"bark_error": error}
            )
        )
        cases.append(stub_case(valid_body(), sent=True, metadata={"bark_error": error}))
    cases.append(stub_case(valid_body(), sent=False, metadata={"other": 1}))
    for _ in range(250):
        cases.append(
            stub_case(
                random_body(rng),
                lang=rng.choice(LANGUAGES),
                settings=rng.choice(SETTINGS_POOL),
                sent=rng.random() < 0.5,
                metadata=(
                    {"bark_error": rng.choice(BARK_ERRORS)}
                    if rng.random() < 0.5
                    else {}
                ),
            )
        )
    return cases


def b64(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii")


def raw_cases() -> list[dict[str, Any]]:
    """Bodies that the route turns away before it reads a field."""
    bodies: list[tuple[str, bytes]] = [
        ("empty", b""),
        ("blank", b"  "),
        ("array", b"[]"),
        ("array of objects", b'[{"bark_device_key": "k"}]'),
        ("null", b"null"),
        ("number", b"5"),
        ("string", b'"text"'),
        ("true", b"true"),
        ("open brace", b"{"),
        ("trailing comma", b'{"bark_device_key": "k",}'),
        ("two documents", b'{"a":1}{"b":2}'),
        ("invalid utf-8", b'{"bark_device_key": "\xff"}'),
        ("deep", b"[" * 40 + b"]" * 40),
        ("empty object", b"{}"),
        ("object with a blank key", b'{"bark_device_key": "  "}'),
        ("object with a bad type", b'{"bark_device_key": "k", "bark_url": 5}'),
    ]
    types: list[str | None] = [
        "application/json",
        None,
        "text/plain",
        "application/x-www-form-urlencoded",
    ]
    cases: list[dict[str, Any]] = []
    for name, data in bodies:
        for content_type in types:
            case: dict[str, Any] = {"name": name, "raw_b64": b64(data)}
            if content_type is not None:
                case["content_type"] = content_type
            cases.append(case)
    for lang in ["zh-CN", "zh-TW", "en"]:
        cases.append(
            {
                "name": "not json, in a language",
                "raw_b64": b64(b"[]"),
                "content_type": "application/json",
                "headers": {"Accept-Language": lang},
            }
        )
    return cases


class Capture:
    """A server on a loopback port that logs requests and answers as scripted."""

    def __init__(self, replies: list[dict[str, Any]]) -> None:
        self.replies = list(replies)
        self.requests: list[dict[str, Any]] = []
        self.lock = threading.Lock()
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def do_POST(self) -> None:
                outer.handle(self)

            def log_message(self, format: str, *args: Any) -> None:
                return

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.port = int(self.server.server_address[1])
        threading.Thread(
            target=self.server.serve_forever,
            kwargs={"poll_interval": 0.01},
            daemon=True,
        ).start()

    def handle(self, handler: http.server.BaseHTTPRequestHandler) -> None:
        length = int(handler.headers.get("Content-Length") or 0)
        body = handler.rfile.read(length)
        headers = {
            name: handler.headers[name]
            for name in LOGGED_HEADERS
            if handler.headers.get(name) is not None
        }
        # `handler.path` folds a leading `//` into `/`. The request line has what the client sent.
        target = handler.requestline.split(" ", 1)[1].rsplit(" ", 1)[0]
        with self.lock:
            self.requests.append(
                {
                    "method": handler.command,
                    "path": target,
                    "headers": headers,
                    "body": body.decode("utf-8", "replace"),
                }
            )
            reply = self.replies.pop(0) if self.replies else SUCCESS
        time.sleep(reply.get("delay_ms", 0) / 1000)
        handler.close_connection = True
        if reply.get("abort"):
            try:
                handler.connection.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            return
        payload = str(reply.get("body", "")).encode("utf-8")
        try:
            handler.send_response(int(reply.get("status", 200)))
            if reply.get("content_type"):
                handler.send_header("Content-Type", reply["content_type"])
            handler.send_header("Content-Length", str(len(payload)))
            handler.send_header("Connection", "close")
            handler.end_headers()
            handler.wfile.write(payload)
            handler.wfile.flush()
        except OSError:
            # The client gave up before the answer came.
            return

    def close(self) -> None:
        self.server.shutdown()
        self.server.server_close()


SUCCESS: dict[str, Any] = {
    "status": 200,
    "content_type": "application/json",
    "body": '{"code":200,"message":"success"}',
}


def closed_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def substitute(value: Any, marks: dict[str, str]) -> Any:
    if isinstance(value, str):
        for mark, text in marks.items():
            value = value.replace(mark, text)
        return value
    if isinstance(value, list):
        return [substitute(item, marks) for item in value]
    if isinstance(value, dict):
        return {key: substitute(item, marks) for key, item in value.items()}
    return value


def unmark(value: Any, back: list[tuple[str, str]]) -> Any:
    if isinstance(value, str):
        for text, mark in back:
            value = value.replace(text, mark)
        return value
    if isinstance(value, list):
        return [unmark(item, back) for item in value]
    if isinstance(value, dict):
        return {key: unmark(item, back) for key, item in value.items()}
    return value


def run_wire(client: Any, case: dict[str, Any]) -> dict[str, Any]:
    server = Capture(case.get("replies", []))
    marks = {
        "@BASE@": f"http://127.0.0.1:{server.port}",
        "@PORT@": str(server.port),
        "@DEAD@": f"http://127.0.0.1:{closed_port()}",
    }
    back = [
        (f"http://127.0.0.1:{server.port}", "@BASE@"),
        (f"127.0.0.1:{server.port}", "@HOSTPORT@"),
    ]
    sleeps: list[float] = []
    original_sleep = SyncBackend.sleep

    def spy_sleep(self: SyncBackend, seconds: float) -> None:
        sleeps.append(seconds)
        original_sleep(self, seconds)

    sent = dict(case)
    if "body" in case:
        sent["body"] = substitute(case["body"], marks)
    started = time.monotonic()
    try:
        with (
            mock.patch.object(SyncBackend, "sleep", spy_sleep),
            mock.patch.object(notification, "time", FIXED_TIME),
            with_settings(case.get("settings", {})),
        ):
            answer = post(client, PATH, sent)
    finally:
        server.close()
    elapsed = time.monotonic() - started
    out: dict[str, Any] = {**answer, "requests": unmark(server.requests, back)}
    if case.get("spy_retries"):
        out["retry_sleeps"] = sleeps
    if "elapsed" in case:
        low, high = case["elapsed"]
        assert low <= elapsed <= high, f"{case['name']}: {elapsed:.2f} s"
    return out


def wire_body(**over: Any) -> dict[str, Any]:
    body: dict[str, Any] = {"bark_device_key": KEY, "bark_url": "@BASE@/push"}
    body.update(over)
    return body


def wire(name: str, body: dict[str, Any], **extra: Any) -> dict[str, Any]:
    return {"name": name, "body": body, **extra}


def reply(
    status: int, body: str, content_type: str | None = "application/json"
) -> dict[str, Any]:
    out: dict[str, Any] = {"status": status, "body": body}
    if content_type:
        out["content_type"] = content_type
    return out


LONG_TEXT = "line of text " * 80
SECRETS = (
    "token 0123456789abcdef0123456789abcdef0123 and "
    "https://api.push.apple.com/3/device/0123456789abcdef0123 and [AbCdEf0123456789xyz]"
)


def wire_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = [wire("minimal", wire_body())]
    for lang in ["zh-CN", "zh-TW", "en", "fr", "zh-CN,en;q=0.5"]:
        cases.append(
            wire(f"language {lang}", wire_body(), headers={"Accept-Language": lang})
        )
    for key, values in WIRE_OPTION_VALUES.items():
        for value in values:
            cases.append(wire(f"option {key}", wire_body(**{key: value})))
    for _ in range(60):
        body = wire_body()
        for key in rng.sample(sorted(WIRE_OPTION_VALUES), rng.randint(2, 7)):
            body[key] = rng.choice(WIRE_OPTION_VALUES[key])
        cases.append(wire("random options", body))
    for action in ACTIONS:
        for template in [
            "{base_url}/?task_id={task_id}",
            "{base_url}/open",
            "{base_url}/?task_id={task_id}&e={event_id}",
            "",
            "https://t.example/{task_id}",
            "https://t.example/?aiia_test=0",
            5,
        ]:
            cases.append(
                wire(
                    "click action",
                    wire_body(bark_action=action, bark_url_template=template),
                    settings=PUBLIC_SETTINGS,
                )
            )
    for settings in SETTINGS_POOL:
        cases.append(
            wire(
                "click base address",
                wire_body(bark_action="url"),
                settings=settings,
            )
        )
    for icon in ICONS[:3]:
        cases.append(wire("icon", wire_body(bark_icon=icon)))
    for url in [
        "@BASE@/push",
        "@BASE@/push/",
        "  @BASE@/push\n",
        "@BASE@",
        "@BASE@/",
        "@BASE@/push?x=1&y=2",
        "@BASE@/a%20b/push",
        "HTTP://127.0.0.1:@PORT@/push",
    ]:
        cases.append(wire("address", wire_body(bark_url=url)))
    for key in [KEY, " key ", "k" * 40, "\u4e2d\u6587key", "a/b?c=d", "a b"]:
        cases.append(wire("device key", wire_body(bark_device_key=key)))
    answers: list[tuple[str, list[dict[str, Any]]]] = [
        ("ok json", [reply(200, '{"code":200,"message":"success"}')]),
        ("ok text", [reply(200, "OK", "text/plain")]),
        ("ok empty", [reply(200, "", None)]),
        ("created", [reply(201, "")]),
        ("no content", [reply(204, "", None)]),
        ("bad key json", [reply(400, '{"code":400,"message":"device key invalid"}')]),
        ("bad request text", [reply(400, "bad request", "text/plain")]),
        ("bad request empty", [reply(400, "", None)]),
        ("not found", [reply(404, "404 page not found", "text/plain")]),
        ("too many", [reply(429, '{"message":"slow down"}')]),
        ("server error json", [reply(500, '{"code":500,"message":"push failed"}')]),
        ("server error empty", [reply(500, "", None)]),
        (
            "gateway html",
            [reply(502, "<html><body>Bad Gateway</body></html>", "text/html")],
        ),
        ("redirect", [reply(302, "moved", "text/plain")]),
        ("continue", [reply(100, "", None)]),
        ("json mismatch", [reply(500, "{not json", "application/json")]),
        ("json text under text type", [reply(500, '{"a": 1}', "text/plain")]),
        ("json array", [reply(500, '["a", 1, null, true]')]),
        ("json string", [reply(500, '"just a string"')]),
        ("json number", [reply(500, "12345")]),
        ("json null", [reply(500, "null")]),
        ("json empty object", [reply(500, "{}")]),
        (
            "json nested",
            [reply(500, '{"a": {"b": [1, 2.5, "x"]}, "c": null, "d": true}')],
        ),
        (
            "json unicode",
            [reply(500, '{"message": "\u4e2d\u6587 \\u00e9 \\ud83d\\ude00"}')],
        ),
        ("long text", [reply(500, LONG_TEXT, "text/plain")]),
        ("long json", [reply(500, '{"message": "' + "m" * 900 + '"}')]),
        ("secrets in text", [reply(500, SECRETS, "text/plain")]),
        ("secrets in json", [reply(500, '{"message": "' + SECRETS + '"}')]),
        ("wide chars at the cut", [reply(500, "\u4e2d" * 400, "text/plain")]),
        (
            "cut inside a pair",
            [reply(500, "x" * 299 + "\U0001f600" + "y" * 50, "text/plain")],
        ),
        ("utf-8 header", [reply(500, "\u00e9\u4e2d", "text/plain; charset=utf-8")]),
        ("latin-1 header", [reply(500, "caf\u00e9", "text/plain; charset=latin-1")]),
    ]
    for name, replies in answers:
        cases.append(wire(f"answer {name}", wire_body(), replies=replies))
        cases.append(
            wire(
                f"answer {name} in Chinese",
                wire_body(),
                replies=replies,
                headers={"Accept-Language": "zh-CN"},
            )
        )
    cases.append(
        wire(
            "server aborts",
            wire_body(),
            replies=[{"abort": True}],
        )
    )
    cases.append(
        wire(
            "late answer within the timeout",
            wire_body(),
            replies=[{**reply(200, '{"code":200}'), "delay_ms": 300}],
        )
    )
    cases.append(wire("unsendable address", wire_body(bark_url="ftp://127.0.0.1/push")))
    cases.append(wire("address without a host", wire_body(bark_url="http://")))
    cases.append(wire("empty address", wire_body(bark_url="")))
    cases.append(wire("blank address", wire_body(bark_url="   ")))
    cases.append(wire("null address", wire_body(bark_url=None)))
    cases.append(wire("null icon", wire_body(bark_icon=None)))
    cases.append(
        wire(
            "null action",
            wire_body(bark_action=None),
            settings=PUBLIC_SETTINGS,
        )
    )
    cases.append(
        wire("null template", wire_body(bark_url_template=None, bark_action="url"))
    )
    cases.append(
        wire("title and body only", wire_body(bark_icon="", bark_action="none"))
    )
    return cases


def slow_cases() -> list[dict[str, Any]]:
    return [
        wire(
            "connection refused",
            {"bark_device_key": KEY, "bark_url": "@DEAD@/push"},
            spy_retries=True,
            elapsed=[1.4, 4.0],
        ),
        wire(
            "no answer within the timeout",
            wire_body(),
            replies=[{**reply(200, '{"code":200}'), "delay_ms": 12000}],
            elapsed=[10.0, 11.5],
        ),
        wire(
            "saved timeout is not read",
            wire_body(),
            replies=[{**reply(200, '{"code":200}'), "delay_ms": 2500}],
            process_timeout=2,
            elapsed=[2.4, 5.0],
        ),
    ]


def main() -> None:
    rng = random.Random(20260604)
    client = make_client(19794)
    stub = [{"in": case, "out": run_stub(client, case)} for case in stub_cases(rng)]
    raw = [{"in": case, "out": run_wire(client, case)} for case in raw_cases()]
    wires = [{"in": case, "out": run_wire(client, case)} for case in wire_cases(rng)]
    slow = [{"in": case, "out": run_wire(client, case)} for case in slow_cases()]
    write_vectors(
        "notify_send_test_bark",
        {"stub": stub, "raw": raw, "wire": wires, "slow": slow},
    )


if __name__ == "__main__":
    main()
