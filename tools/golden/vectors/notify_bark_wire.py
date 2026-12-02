"""Record the requests that the Bark channel sends, against a capture server.

Each case starts one or two small HTTP servers on loopback ports. A server logs every request
(method, path, a fixed set of headers, body) and answers as the case scripts it: a status, a
body, a delay, a hold until the case releases it, or no answer at all. The recorder runs the real
`BarkNotificationProvider` with real `httpx` through the steps of the case and writes the steps,
the results and the logs. The Rust test runs the same steps against its own servers and compares.

Addresses in a case use the markers `@BASE1@`, `@HOSTPORT1@`, `@PORT1@` (the first server),
`@BASE2@` (the second server) and `@DEAD@` (a port that nothing listens on). The logs hold the
markers again, so that they do not depend on the port.

Steps:
- `send`: send an event and wait for the result.
- `spawn` / `join`: send in the background, collect the result later.
- `await_requests`: wait until a server has received a number of requests.
- `release`: let a server answer the oldest held requests.
- `retract`, `retract_background`, `wait_for_retractions`, `set_config`, `close`, `sleep`.
"""

from __future__ import annotations

import copy
import http.server
import itertools
import logging
import random
import socket
import threading
import time
from typing import Any
from unittest import mock

import _notify  # noqa: F401  (points the baseline at a temp config)
from _notify import make_event, python_config
from _util import write_vectors
from httpcore._backends.sync import SyncBackend

from ai_intervention_agent.notification_providers import BarkNotificationProvider

logging.disable(logging.CRITICAL)

LOGGED_HEADERS = [
    "host",
    "content-type",
    "user-agent",
    "content-length",
    "authorization",
]
DEFAULT_REPLY: dict[str, Any] = {
    "status": 200,
    "content_type": "application/json",
    "body": '{"code":200,"message":"success"}',
}
STEP_TIMEOUT = 20.0


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


class CaptureServer:
    """A server on a loopback port that logs requests and answers as scripted."""

    def __init__(
        self, replies: list[dict[str, Any]], port: int = 0, start_after: float = 0.0
    ) -> None:
        self.replies = list(replies)
        self.requests: list[dict[str, Any]] = []
        self.arrived = 0
        self.condition = threading.Condition()
        self.gates: list[threading.Event] = []
        self.released = 0
        self.port = port or free_port()
        self.server: http.server.ThreadingHTTPServer | None = None
        self.thread: threading.Thread | None = None
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def do_POST(self) -> None:
                outer.handle(self)

            def log_message(self, format: str, *args: Any) -> None:
                return

        self.handler = Handler
        if start_after > 0:
            threading.Thread(
                target=lambda: (time.sleep(start_after), self.start()), daemon=True
            ).start()
        else:
            self.start()

    def start(self) -> None:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", self.port), self.handler)
        server.block_on_close = False
        self.server = server
        self.thread = threading.Thread(
            target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
        )
        self.thread.start()

    def handle(self, handler: http.server.BaseHTTPRequestHandler) -> None:
        length = int(handler.headers.get("Content-Length") or 0)
        body = handler.rfile.read(length)
        headers = {
            name: handler.headers[name]
            for name in LOGGED_HEADERS
            if handler.headers.get(name) is not None
        }
        # `handler.path` has a leading `//` folded into `/`. The request line has what the
        # client sent.
        target = handler.requestline.split(" ", 1)[1].rsplit(" ", 1)[0]
        with self.condition:
            self.requests.append(
                {
                    "method": handler.command,
                    "path": target,
                    "headers": headers,
                    "body": body.decode("utf-8", "replace"),
                }
            )
            reply = self.replies.pop(0) if self.replies else DEFAULT_REPLY
            gate = None
            if reply.get("hold"):
                gate = threading.Event()
                self.gates.append(gate)
            self.arrived += 1
            self.condition.notify_all()
        if gate is not None:
            gate.wait(STEP_TIMEOUT)
        time.sleep(float(reply.get("delay", 0.0)) if not reply.get("stall") else 0.0)
        handler.close_connection = True
        if reply.get("abort"):
            try:
                handler.connection.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            return
        payload = (
            bytes.fromhex(reply["body_hex"])
            if "body_hex" in reply
            else str(reply.get("body", "")).encode("utf-8")
        )
        try:
            handler.send_response(int(reply.get("status", 200)))
            if reply.get("content_type"):
                handler.send_header("Content-Type", reply["content_type"])
            for name, value in reply.get("headers", {}).items():
                handler.send_header(name, value)
            promised = len(payload) + (100 if reply.get("stall") else 0)
            handler.send_header("Content-Length", str(promised))
            handler.send_header("Connection", "close")
            handler.end_headers()
            handler.wfile.write(payload)
            handler.wfile.flush()
        except OSError:
            # The client gave up (a timeout) before the answer came.
            return
        if reply.get("stall"):
            time.sleep(float(reply.get("delay", 0.0)))

    def wait_requests(self, count: int) -> None:
        with self.condition:
            if not self.condition.wait_for(
                lambda: self.arrived >= count, timeout=STEP_TIMEOUT
            ):
                raise RuntimeError(f"only {self.arrived} of {count} requests arrived")

    def release(self, count: int) -> None:
        with self.condition:
            for gate in self.gates[self.released : self.released + count]:
                gate.set()
            self.released += count

    def close(self) -> None:
        for gate in self.gates:
            gate.set()
        if self.server is not None:
            self.server.shutdown()
            self.server.server_close()


def substitute(value: Any, marks: dict[str, str]) -> Any:
    if isinstance(value, str):
        for mark, text in marks.items():
            value = value.replace(mark, text)
        return value
    if isinstance(value, list):
        return [substitute(item, marks) for item in value]
    if isinstance(value, dict):
        return {
            substitute(key, marks): substitute(item, marks)
            for key, item in value.items()
        }
    return value


def run_case(case: dict[str, Any]) -> dict[str, Any]:
    first = CaptureServer(
        case.get("replies", []), start_after=float(case.get("late_server", 0.0))
    )
    second = (
        CaptureServer(case.get("replies2", [])) if case.get("servers", 1) > 1 else None
    )
    dead = free_port()
    servers = [first, second]
    marks: dict[str, str] = {
        "@HOSTPORT1@": f"127.0.0.1:{first.port}",
        "@BASE1@": f"http://127.0.0.1:{first.port}",
        "@PORT1@": str(first.port),
        "@DEAD@": f"http://127.0.0.1:{dead}",
    }
    back: list[tuple[str, str]] = [
        (f"http://127.0.0.1:{first.port}", "@BASE1@"),
        (f"127.0.0.1:{first.port}", "@HOSTPORT1@"),
        (f":{first.port}", ":@PORT1@"),
    ]
    if second is not None:
        marks["@BASE2@"] = f"http://127.0.0.1:{second.port}"
        marks["@HOSTPORT2@"] = f"127.0.0.1:{second.port}"
        back += [
            (f"http://127.0.0.1:{second.port}", "@BASE2@"),
            (f"127.0.0.1:{second.port}", "@HOSTPORT2@"),
        ]
    back.append((f"http://127.0.0.1:{dead}", "@DEAD@"))

    def normalize(value: Any) -> Any:
        if isinstance(value, str):
            for text, mark in back:
                value = value.replace(text, mark)
            return value
        if isinstance(value, list):
            return [normalize(item) for item in value]
        if isinstance(value, dict):
            return {normalize(key): normalize(item) for key, item in value.items()}
        return value

    provider = BarkNotificationProvider(
        python_config(substitute(case["config"], marks))
    )
    background: dict[str, tuple[threading.Thread, dict[str, Any], Any]] = {}
    results: list[Any] = []
    sleeps: list[float] = []
    original_sleep = SyncBackend.sleep

    def spy_sleep(self: SyncBackend, seconds: float) -> None:
        sleeps.append(seconds)
        original_sleep(self, seconds)

    try:
        with mock.patch.object(SyncBackend, "sleep", spy_sleep):
            for step in case["steps"]:
                op = step["op"]
                if op in ("send", "spawn"):
                    event = make_event(substitute(step["event"], marks))
                    if op == "send":
                        ok = provider.send(event)
                        results.append(
                            {"ok": ok, "metadata": copy.deepcopy(event.metadata)}
                        )
                    else:
                        holder: dict[str, Any] = {}

                        def work(
                            event: Any = event, holder: dict[str, Any] = holder
                        ) -> None:
                            holder["ok"] = provider.send(event)

                        thread = threading.Thread(target=work, daemon=True)
                        thread.start()
                        background[step["name"]] = (thread, holder, event)
                        results.append(None)
                elif op == "join":
                    thread, holder, event = background[step["name"]]
                    thread.join(STEP_TIMEOUT)
                    results.append(
                        {"ok": holder["ok"], "metadata": copy.deepcopy(event.metadata)}
                    )
                elif op == "await_requests":
                    servers[step.get("server", 0)].wait_requests(step["count"])
                    results.append(None)
                elif op == "release":
                    servers[step.get("server", 0)].release(step.get("count", 1))
                    results.append(None)
                elif op == "sleep":
                    time.sleep(step["seconds"])
                    results.append(None)
                elif op == "retract":
                    done = provider.retract(step["task"], step.get("timeout"))
                    results.append({"accepted": done})
                elif op == "retract_background":
                    provider.retract_in_background(step["task"])
                    results.append(None)
                elif op == "wait_for_retractions":
                    results.append(
                        {"done": provider.wait_for_retractions(step["timeout"])}
                    )
                elif op == "set_config":
                    provider.config = python_config(substitute(step["config"], marks))
                    results.append(None)
                elif op == "close":
                    provider.close()
                    results.append(None)
                else:
                    raise RuntimeError(f"unknown step {op}")
    finally:
        for server in servers:
            if server is not None:
                server.close()
        provider.close()
    out: dict[str, Any] = {
        "results": normalize(results),
        "requests": normalize(first.requests),
        "requests2": normalize(second.requests) if second is not None else [],
    }
    if case.get("spy_retries"):
        out["retry_sleeps"] = sleeps
    return out


# --- case builders ---------------------------------------------------------------------------

TIMESTAMP = 1700000000.5


def cfg(**over: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "bark_enabled": True,
        "bark_url": "@BASE1@/push",
        "bark_device_key": "KEY123",
        "bark_timeout": 3,
        "bark_url_template": "",
    }
    base.update(over)
    return base


def ev(
    id_: str = "e1", title: str = "Title", message: str = "Body", **metadata: Any
) -> dict[str, Any]:
    return {
        "id": id_,
        "title": title,
        "message": message,
        "metadata": metadata,
        "timestamp": TIMESTAMP,
    }


def single(
    name: str, config: dict[str, Any], event: dict[str, Any], **extra: Any
) -> dict[str, Any]:
    return {
        "name": name,
        "config": config,
        "steps": [{"op": "send", "event": event}],
        **extra,
    }


rng = random.Random(23)
cases: dict[str, list[dict[str, Any]]] = {}

# --- payload: many settings and events, the server accepts everything -----------------------

TEXTS = [
    "Title",
    "New task",
    "",
    " ",
    "\t\n",
    "\u3000",
    "  padded  ",
    "\u4e2d\u6587 \U0001f600",
    "line1\nline2",
    'quote " and \\ back',
    "ctrl \x01 \x1f \x7f \u2028",
    "tab\there\bback\fform\rret\x0b",
    "<b>&amp;</b>",
    "x" * 300,
    "y" * 1500,
]
NONBLANK_TEXTS = [text for text in TEXTS if text.strip()]
LONG_TEXTS = ["Z" * 2500, "\u4e2d" * 1500, "<>&" * 900, "line\n" * 700]
URLS = [
    "https://a.b/c",
    "  http://phone.example/p  ",
    "http://127.0.0.1:1/x",
    "http://localhost/x",
    "https://[::1]/x",
    "not a url",
    "",
    "   ",
    "app://open/x",
    "https://a.b/c d",
    "x://y",
    None,
    5,
    True,
    ["https://a.b"],
]
COPIES = ["text to copy", "  padded copy  ", "", "   ", None, 5, "\u4e2d\u6587"]
BASES = [
    "http://h:8000",
    "http://h:8000///",
    "",
    None,
    3,
    "ftp://x",
    "http://127.0.0.1:9",
    " http://h ",
]
TASKS = [
    "t-1",
    "a b#c&d?e",
    "\u4e2d\u6587",
    "",
    12,
    1.5,
    True,
    None,
    ["x"],
    {"a": 1},
    "x" * 80,
    "{task}",
]
TEMPLATES = [
    "",
    "{base_url}/?task_id={task_id}",
    "{base_url}/t/{task_id}/{event_id}",
    "https://app.example/x?id={task_id}",
    "{missing}/x",
    "{base_url}",
    "{",
    "{0}",
    "{task_id[99]}",
    "{task_id!r}",
    "   ",
    "custom://{task_id}",
    "{task_id:>10}",
    "http://127.0.0.1/{task_id}",
    "http://[::1]:8/x",
    "{base_url}/a b/{task_id}",
    " https://app.example/{event_id} ",
    "{{base_url}}/x",
]
ACTIONS = [
    "none",
    "url",
    "copy",
    " url ",
    "COPY",
    "HTTP://x.y/z",
    "https://phone.example/page",
    "http://127.0.0.1:8000/",
    "http://localhost/",
    "https://[::1]/",
    "ftp://x",
    "bogus",
    "",
    "None",
]
ALLOWED: dict[str, list[Any]] = {
    "group": ["g", "", 5, None, ["x"], "x" * 150],
    "level": [
        "critical",
        "active",
        "timeSensitive",
        "passive",
        "bogus",
        5,
        None,
        "CRITICAL",
    ],
    "badge": [1, 0, -1, 2.5, "3", None, True, 1e-07, 1e16, 100.0, 123456789.125],
    "autoCopy": ["1", 1, True, None, "yes"],
    "isArchive": ["1", "0", 1, "always", None],
    "sound": ["bell", "", 5, None, "a b"],
    "event": ["e", {"x": 1}, 3, None],
    "count": [3, 1.0, "2", None],
    "source": ["mcp", None, ["a"]],
}
RESERVED: dict[str, list[Any]] = {
    "title": ["T2", None],
    "body": ["B2", 5],
    "device_key": ["other", None],
    "icon": ["i", None],
    "action": ["url", None],
}
CONFIG_CHOICES: dict[str, list[Any]] = {
    "bark_url": [
        "@BASE1@/push",
        "  @BASE1@/push\n",
        "@BASE1@/push/",
        "@BASE1@/push?x=1",
        "@BASE1@",
        "HTTP://@HOSTPORT1@/push",
    ],
    "bark_device_key": ["KEY123", " KEY ", "k" * 40, "\u00e9\u4e2d", "a b", "", "  "],
    "bark_icon": ["", " https://x/i.png ", "https://x/i.png?a=b&c=d", "\ticon\n"],
    "bark_action": ACTIONS,
    "bark_url_template": TEMPLATES,
    "bark_level": [
        "default",
        "active",
        "timeSensitive",
        "passive",
        "critical",
        "CRITICAL",
        "bogus",
        "",
    ],
    "bark_volume": [-1, 0, 5, 10, 11],
    "bark_sound": ["", " alarm ", "alarm.caf", "a b"],
    "bark_call": [True, False],
    "bark_group": ["", " g ", "x" * 150, "line\nbreak", "\u00e9" * 120],
    "bark_is_archive": ["default", "always", "never", "1", "bogus"],
    "bark_ttl": [-5, 0, 1, 3600, 31536001],
    "bark_subtitle": ["", " s ", "y" * 150],
    "bark_image": ["", " https://x/y.png ", "x" * 2100],
    "bark_markdown": [True, False, False],
    "bark_enabled": [True, True, True, False],
}


def random_metadata() -> dict[str, Any]:
    metadata: dict[str, Any] = {}
    for key in ["url", "web_ui_url", "action_url", "link"]:
        if rng.random() < 0.25:
            metadata[key] = rng.choice(URLS)
    for key in ["copy", "copy_text", "copyContent"]:
        if rng.random() < 0.2:
            metadata[key] = rng.choice(COPIES)
    if rng.random() < 0.5:
        metadata["base_url"] = rng.choice(BASES)
    if rng.random() < 0.6:
        metadata["task_id"] = rng.choice(TASKS)
    if rng.random() < 0.15:
        metadata["test"] = rng.choice([True, False, 0, 1, "yes", ""])
    for key, values in ALLOWED.items():
        if rng.random() < 0.2:
            metadata[key] = rng.choice(values)
    for key, values in RESERVED.items():
        if rng.random() < 0.1:
            metadata[key] = rng.choice(values)
    if rng.random() < 0.3:
        metadata["full_message"] = rng.choice(LONG_TEXTS + TEXTS)
    if rng.random() < 0.1:
        metadata["other"] = {"nested": [1, 2]}
    items = list(metadata.items())
    rng.shuffle(items)
    return dict(items)


payload_cases: list[dict[str, Any]] = []
payload_cases.append(single("plain", cfg(), ev()))
for index in range(900):
    section: dict[str, Any] = cfg()
    for name, choices in CONFIG_CHOICES.items():
        if rng.random() < 0.35:
            section[name] = rng.choice(choices)
    event = ev(
        id_=rng.choice(["e1", "notification_1_abcdef12", "", "\u00e9\u4e2d"]),
        title=rng.choice(TEXTS if rng.random() < 0.1 else NONBLANK_TEXTS),
        message=rng.choice(
            TEXTS
            if rng.random() < 0.1
            else NONBLANK_TEXTS
            if rng.random() < 0.7
            else LONG_TEXTS
        ),
    )
    event["metadata"] = random_metadata()
    payload_cases.append(single(f"payload-{index}", section, event))

# The link of a tap. Each of the four keys is absent or holds a good link, a blank, a text that is
# no link or a link to this machine. The keys go in the reverse of the order of priority, so that
# the order of the metadata is not taken for it. A template stands behind them.
LINK_KEYS = ["url", "web_ui_url", "action_url", "link"]
LINK_VALUES = {
    "valid": "https://phone.example/{key}",
    "blank": "   ",
    "invalid": "not a url",
    "loopback": "http://127.0.0.1:9/{key}",
}
for states in itertools.product(["absent", *LINK_VALUES], repeat=len(LINK_KEYS)):
    links = {
        key: LINK_VALUES[state].format(key=key)
        for key, state in reversed(list(zip(LINK_KEYS, states, strict=True)))
        if state != "absent"
    }
    payload_cases.append(
        single(
            f"link-{len(payload_cases)}",
            cfg(bark_action="url", bark_url_template="https://tpl.example/t/{task_id}"),
            ev(task_id="t 1", **links),
        )
    )

# The template: a base address and a task id of every kind, in three templates.
for base, task, template in itertools.product(
    BASES,
    TASKS,
    [
        "{base_url}/?task_id={task_id}",
        "{base_url}/t/{task_id}/{event_id}",
        "https://app.example/x?id={task_id}",
    ],
):
    payload_cases.append(
        single(
            f"template-{len(payload_cases)}",
            cfg(bark_action="url", bark_url_template=template),
            ev(base_url=base, task_id=task),
        )
    )
cases["payload"] = payload_cases

# --- answers: statuses and bodies, with and without the detail on the event ------------------

TOKEN = "f" * 64
ANSWER_BODIES: list[dict[str, Any]] = [
    {"content_type": "application/json", "body": '{"code":200,"message":"success"}'},
    {
        "content_type": "application/json",
        "body": '{"code":400,"message":"failed to get device token: invalid key"}',
    },
    {
        "content_type": "application/json",
        "body": '{"message":"x","extra":[1,2.5,null,true,{"a":"b"}],"n":1e-07,"big":1e16}',
    },
    {"content_type": "application/json", "body": '"just a string"'},
    {"content_type": "application/json", "body": "[1,2,3]"},
    {"content_type": "application/json", "body": "123"},
    {"content_type": "application/json", "body": "null"},
    {"content_type": "application/json", "body": "true"},
    {"content_type": "application/json", "body": '{"a":1,"a":2,"b":"it\'s \\"q\\""}'},
    {
        "content_type": "application/json",
        "body": '{"\u00e9":"\u4e2d","emoji":"\\ud83d\\ude00"}',
    },
    {"content_type": "text/plain", "body": "Bad Gateway"},
    {"content_type": "text/html", "body": "<html><body><h1>502</h1></body></html>"},
    {"content_type": None, "body": ""},
    {"content_type": "text/plain", "body": "   "},
    {
        "content_type": "text/plain",
        "body": "text with https://api.push.apple.com/3/device/" + TOKEN + " end",
    },
    {
        "content_type": "application/json",
        "body": '{"message":"key [abcdefgh12345678] and ' + TOKEN + '"}',
    },
    {"content_type": "text/plain", "body": "e" * 3000},
    {"content_type": "text/plain", "body": "\u4e2d" * 1000},
    {"content_type": "text/plain", "body_hex": "fffe41"},
    {"content_type": "text/plain; charset=latin-1", "body_hex": "e92d41"},
    {"content_type": "text/plain; charset=ISO-8859-1", "body_hex": "e9"},
    {"content_type": 'text/plain; charset="utf-8"', "body_hex": "c3a9"},
    {"content_type": "text/plain; charset=ascii", "body_hex": "e9414243"},
    {"content_type": "text/plain; charset=x-unknown", "body_hex": "c3a9ff"},
    {"content_type": "application/json", "body_hex": "efbbbf7b2261223a317d"},
    {"content_type": "application/json", "body": '{"a": }'},
]
STATUSES = [
    200,
    201,
    204,
    299,
    300,
    301,
    302,
    304,
    400,
    401,
    403,
    404,
    429,
    499,
    500,
    502,
    503,
    504,
    524,
    599,
]
answer_cases: list[dict[str, Any]] = []
for status in STATUSES:
    for body in rng.sample(ANSWER_BODIES, 5):
        debug = rng.choice([True, False])
        test = rng.choice([True, False])
        metadata: dict[str, Any] = {"test": True} if test else {}
        answer_cases.append(
            single(
                f"answer-{status}-{len(answer_cases)}",
                cfg(debug=debug),
                ev(**metadata),
                replies=[
                    {
                        "status": status,
                        "headers": {"Location": "http://elsewhere/"}
                        if 300 <= status < 400
                        else {},
                        **body,
                    }
                ],
            )
        )
for index, body in enumerate(ANSWER_BODIES):
    answer_cases.append(
        single(
            f"answer-body-{index}",
            cfg(debug=True),
            ev(),
            replies=[{"status": 500, **body}],
        )
    )
# Texts that read differently under another charset.
for index, body in enumerate(
    [
        {"content_type": "text/plain; charset=ascii", "body_hex": "c3a941"},
        {"content_type": "text/plain; charset=US-ASCII", "body_hex": "c3a9"},
        {"content_type": "text/plain; charset=utf-8", "body_hex": "e9"},
        {"content_type": "text/plain; charset=utf-8", "body_hex": "c3a9"},
        {"content_type": "text/plain; charset=latin-1", "body_hex": "c3a9"},
    ]
):
    answer_cases.append(
        single(
            f"answer-charset-{index}",
            cfg(debug=True),
            ev(),
            replies=[{"status": 500, **body}],
        )
    )
cases["answers"] = answer_cases

# --- addresses: what the server sees for each form of bark_url -------------------------------

URL_FORMS = [
    "@BASE1@",
    "@BASE1@/",
    "@BASE1@/push",
    "@BASE1@/push/",
    "@BASE1@/a%20b",
    "@BASE1@/a b",
    "@BASE1@/a/../push",
    "@BASE1@/./push",
    "@BASE1@/a/./b/../c",
    "@BASE1@?x=1",
    "@BASE1@/push?x=1&y=a b",
    "@BASE1@/push?",
    "@BASE1@/push#frag",
    "@BASE1@/\u4e2d\u6587",
    "@BASE1@/%E4%B8%AD",
    "@BASE1@//x",
    "@BASE1@/a;b=c,d",
    "@BASE1@/a[b]c|d^e",
    "@BASE1@/{x}",
    "@BASE1@/%zz%41",
    "@BASE1@/a'b",
    '@BASE1@/a"b',
    "@BASE1@/a<b>c",
    "@BASE1@/a`b",
    "@BASE1@/a{b}",
    "@BASE1@/a\\b",
    "@BASE1@/a^b",
    "@BASE1@/a|b",
    "@BASE1@/a%2Fb",
    "@BASE1@/a%2fb",
    "@BASE1@/!$&()*+,;=:@",
    "@BASE1@/push?a='b'&c=[d]|^",
    '@BASE1@/push?a="b"<c>`d`{e}',
    "@BASE1@/push?a=%zz&b=%41",
    "@BASE1@/push?a=\\b",
    "@BASE1@/push?q=\u4e2d&r=\U0001f600",
    "@BASE1@/\U0001f600",
    "@BASE1@/%00",
    "@BASE1@/a\tb",
    "@BASE1@/a\x7fb",
    "@BASE1@/p?q=\u4e2d",
    "HTTP://@HOSTPORT1@/push",
    "Http://@HOSTPORT1@/Push",
    "http://localhost:@PORT1@/push",
    "http://LOCALHOST:@PORT1@/push",
    "http://user:pass@@HOSTPORT1@/push",
    "http://user@@HOSTPORT1@/push",
    "http://us er:p%40ss@@HOSTPORT1@/push",
    "http://:pass@@HOSTPORT1@/push",
    "http://@@HOSTPORT1@/push",
    "@HOSTPORT1@/push",
    "ftp://@HOSTPORT1@/push",
    "http://",
    "http://:@PORT1@/push",
    "http://127.0.0.1:99999/push",
    "http://127.0.0.1:abc/push",
    "http://[::1/push",
    "http://a b/push",
    "http://256.1.1.1/push",
    "@DEAD@/push",
    "",
    "   ",
    "push",
    "https:",
]
url_cases = [
    single(f"url-{index}", cfg(bark_url=form), ev())
    for index, form in enumerate(URL_FORMS)
]
cases["urls"] = url_cases

# --- failures: no answer, slow answers, a server that is not there ---------------------------

failure_cases: list[dict[str, Any]] = []
failure_cases.append(single("abort", cfg(), ev(), replies=[{"abort": True}]))
failure_cases.append(
    single(
        "abort-with-task",
        cfg(bark_retract=True),
        ev(task_id="t1"),
        replies=[{"abort": True}],
    )
)
failure_cases.append(
    single(
        "read-timeout",
        cfg(bark_timeout=1),
        ev(),
        replies=[{"status": 200, "body": "{}", "delay": 2.5}],
    )
)
failure_cases.append(
    single(
        "read-timeout-debug",
        cfg(bark_timeout=1, debug=True),
        ev(),
        replies=[{"status": 200, "body": "{}", "delay": 2.5}],
    )
)
failure_cases.append(
    single(
        "slow-but-in-time",
        cfg(bark_timeout=2),
        ev(),
        replies=[
            {
                "status": 200,
                "content_type": "application/json",
                "body": "{}",
                "delay": 0.6,
            }
        ],
    )
)
failure_cases.append(
    single(
        "body-stalls",
        cfg(bark_timeout=1),
        ev(),
        replies=[{"status": 200, "body": "partial", "stall": True, "delay": 2.5}],
    )
)
failure_cases.append(
    single(
        "error-body-stalls",
        cfg(bark_timeout=1, debug=True),
        ev(),
        replies=[{"status": 500, "body": "partial", "stall": True, "delay": 2.5}],
    )
)
failure_cases.append(
    single("dead-port", cfg(bark_url="@DEAD@/push"), ev(), spy_retries=True)
)
failure_cases.append(
    single(
        "dead-port-with-task",
        cfg(bark_url="@DEAD@/push", bark_retract=True),
        ev(task_id="t1"),
        spy_retries=True,
    )
)
failure_cases.append(
    single(
        "server-comes-up-late",
        cfg(bark_timeout=2),
        ev(),
        late_server=1.2,
    )
)
failure_cases.append(
    {
        "name": "closed-provider",
        "config": cfg(),
        "steps": [
            {"op": "close"},
            {"op": "send", "event": ev()},
        ],
    }
)
cases["failures"] = failure_cases

# --- retraction: the order of a push and its delete -------------------------------------------

RETRACT = cfg(bark_retract=True)
T1 = ev(task_id="t1")
flows: list[dict[str, Any]] = []


def flow(
    name: str,
    steps: list[dict[str, Any]],
    config: dict[str, Any] | None = None,
    **extra: Any,
) -> None:
    flows.append({"name": name, "config": config or RETRACT, "steps": steps, **extra})


flow(
    "push-then-retract",
    [
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
        {"op": "retract", "task": "t1"},
    ],
)
flow(
    "retract-then-push",
    [
        {"op": "retract", "task": "t1"},
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
    ],
)
flow("retract-of-unknown-task", [{"op": "retract", "task": "nobody"}])
flow(
    "end-during-push",
    [
        {"op": "spawn", "name": "s", "event": T1},
        {"op": "await_requests", "count": 1},
        {"op": "retract", "task": "t1"},
        {"op": "sleep", "seconds": 0.2},
        {"op": "release"},
        {"op": "join", "name": "s"},
    ],
    replies=[{"hold": True}],
)
flow(
    "end-during-push-that-fails-with-400",
    [
        {"op": "spawn", "name": "s", "event": T1},
        {"op": "await_requests", "count": 1},
        {"op": "retract", "task": "t1"},
        {"op": "release"},
        {"op": "join", "name": "s"},
        {"op": "sleep", "seconds": 0.2},
    ],
    replies=[{"hold": True, "status": 400, "body": '{"code":400}'}],
)
flow(
    "end-during-push-that-fails-with-502",
    [
        {"op": "spawn", "name": "s", "event": T1},
        {"op": "await_requests", "count": 1},
        {"op": "retract", "task": "t1"},
        {"op": "release"},
        {"op": "join", "name": "s"},
    ],
    replies=[{"hold": True, "status": 502, "body": "Bad Gateway"}],
)
flow(
    "two-pushes-in-flight",
    [
        {"op": "spawn", "name": "a", "event": T1},
        {"op": "await_requests", "count": 1},
        {"op": "spawn", "name": "b", "event": T1},
        {"op": "await_requests", "count": 2},
        {"op": "retract", "task": "t1"},
        {"op": "release"},
        {"op": "join", "name": "a"},
        {"op": "sleep", "seconds": 0.3},
        {"op": "release"},
        {"op": "join", "name": "b"},
    ],
    replies=[{"hold": True}, {"hold": True}],
)
flow(
    "first-push-fails-second-arrives",
    [
        {"op": "send", "event": T1},
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
    ],
    replies=[{"status": 400, "body": "{}"}, {"status": 200}],
)
flow(
    "push-fails-with-400",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    replies=[{"status": 400, "body": "{}"}],
)
flow(
    "push-fails-with-500",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    replies=[{"status": 500, "body": "{}"}],
)
flow(
    "push-fails-with-302",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    replies=[{"status": 302, "body": ""}],
)
for edge_status in (204, 299, 300, 499, 599):
    flow(
        f"push-answered-with-{edge_status}",
        [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
        replies=[{"status": edge_status, "body": ""}],
    )
flow(
    "push-is-not-answered",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    replies=[{"abort": True}],
)
flow(
    "push-times-out",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    config=cfg(bark_retract=True, bark_timeout=1),
    replies=[{"delay": 2.5}],
)
flow(
    "push-cannot-connect",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    config=cfg(bark_retract=True, bark_url="@DEAD@/push"),
    spy_retries=True,
)
flow(
    "delete-is-refused",
    [
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
        {"op": "retract", "task": "t1"},
    ],
    replies=[{"status": 200}, {"status": 404, "body": "no"}],
)
for delete_status in (204, 299, 300, 404):
    flow(
        f"delete-answered-with-{delete_status}",
        [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
        replies=[{"status": 200}, {"status": delete_status, "body": ""}],
    )
flow(
    "delete-fails-with-500",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    replies=[{"status": 200}, {"status": 500, "body": "no"}],
)
flow(
    "delete-has-a-time-limit",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1", "timeout": 0.5}],
    replies=[{"status": 200}, {"hold": True}],
)
flow(
    "delete-time-limit-below-the-floor",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1", "timeout": 0.0}],
    replies=[{"status": 200}, {"status": 200, "delay": 0.02}],
)
flow(
    "delete-time-limit-above-bark-timeout",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1", "timeout": 60}],
    config=cfg(bark_retract=True, bark_timeout=1),
    replies=[{"status": 200}, {"delay": 2.0}],
)
flow(
    "retract-in-background",
    [
        {"op": "send", "event": T1},
        {"op": "retract_background", "task": "t1"},
        {"op": "wait_for_retractions", "timeout": 5},
        {"op": "wait_for_retractions", "timeout": 5},
    ],
)
flow(
    "wait-for-retractions-gives-up",
    [
        {"op": "send", "event": T1},
        {"op": "retract_background", "task": "t1"},
        {"op": "wait_for_retractions", "timeout": 0.3},
        {"op": "wait_for_retractions", "timeout": 0.1},
        {"op": "await_requests", "count": 2},
    ],
    replies=[{"status": 200}, {"delay": 1.0}],
)
flow(
    "background-retraction-of-a-task-in-flight",
    [
        {"op": "spawn", "name": "s", "event": T1},
        {"op": "await_requests", "count": 1},
        {"op": "retract_background", "task": "t1"},
        {"op": "wait_for_retractions", "timeout": 5},
        {"op": "release"},
        {"op": "join", "name": "s"},
    ],
    replies=[{"hold": True}],
)
flow(
    "two-servers",
    [
        {"op": "send", "event": T1},
        {
            "op": "set_config",
            "config": {
                **RETRACT,
                "bark_url": "@BASE2@/other",
                "bark_device_key": "KEY2",
            },
        },
        {"op": "send", "event": T1},
        {"op": "set_config", "config": {**RETRACT, "bark_url": "@DEAD@/push"}},
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
    ],
    servers=2,
)
flow(
    "same-server-twice-is-one-delete",
    [
        {"op": "send", "event": T1},
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
    ],
)
flow(
    "same-url-other-key-is-another-server",
    [
        {"op": "send", "event": T1},
        {"op": "set_config", "config": {**RETRACT, "bark_device_key": "KEY2"}},
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
    ],
)
flow(
    "tasks-are-independent",
    [
        {"op": "send", "event": ev(task_id="a")},
        {"op": "send", "event": ev(task_id="b")},
        {"op": "retract", "task": "a"},
        {"op": "send", "event": ev(task_id="b")},
        {"op": "retract", "task": "b"},
    ],
)
flow(
    "test-push-is-not-retractable",
    [
        {"op": "send", "event": ev(task_id="t1", test=True)},
        {"op": "retract", "task": "t1"},
    ],
)
flow(
    "falsy-test-flag-is-retractable",
    [
        {"op": "send", "event": ev(task_id="t1", test=False)},
        {"op": "send", "event": ev(task_id="t1", test=0)},
        {"op": "send", "event": ev(task_id="t1", test="")},
        {"op": "send", "event": ev(task_id="t1", test=[])},
        {"op": "send", "event": ev(task_id="t1", test={})},
        {"op": "send", "event": ev(task_id="t1", test=None)},
        {"op": "retract", "task": "t1"},
    ],
)
flow(
    "truthy-test-flag-is-not-retractable",
    [
        {"op": "send", "event": ev(task_id="t1", test="yes")},
        {"op": "send", "event": ev(task_id="t1", test=1)},
        {"op": "send", "event": ev(task_id="t1", test=[0])},
        {"op": "send", "event": ev(task_id="t1", test={"a": 1})},
        {"op": "retract", "task": "t1"},
    ],
)
flow(
    "no-task-no-retraction",
    [
        {"op": "send", "event": ev()},
        {"op": "send", "event": ev(task_id="")},
        {"op": "send", "event": ev(task_id=7)},
        {"op": "send", "event": ev(task_id=None)},
        {"op": "retract", "task": ""},
    ],
)
flow(
    "retraction-off",
    [{"op": "send", "event": T1}, {"op": "retract", "task": "t1"}],
    config=cfg(bark_retract=False),
)
flow(
    "markdown-and-critical-with-a-task",
    [
        {
            "op": "send",
            "event": ev(task_id="t1", level="critical", full_message="Z" * 2000),
        },
        {"op": "retract", "task": "t1"},
    ],
    config=cfg(
        bark_retract=True, bark_markdown=True, bark_volume=7, bark_level="active"
    ),
)
flow(
    "closed-before-retract",
    [{"op": "send", "event": T1}, {"op": "close"}, {"op": "retract", "task": "t1"}],
)
flow(
    "long-task-id",
    [
        {"op": "send", "event": ev(task_id="t" * 500)},
        {"op": "retract", "task": "t" * 500},
    ],
)
flow(
    "unicode-task-id",
    [
        {"op": "send", "event": ev(task_id="\u4e2d\u6587 \U0001f600")},
        {"op": "retract", "task": "\u4e2d\u6587 \U0001f600"},
    ],
)
flow(
    "retry-after-end-is-not-sent",
    [
        {"op": "send", "event": T1},
        {"op": "retract", "task": "t1"},
        {"op": "send", "event": T1},
        {"op": "send", "event": T1},
    ],
)
cases["retract"] = flows

data: dict[str, Any] = {"timestamp": TIMESTAMP, "groups": {}}
for group, group_cases in cases.items():
    recorded: list[dict[str, Any]] = []
    for case in group_cases:
        recorded.append({**case, **run_case(case)})
    data["groups"][group] = recorded
write_vectors("notify_bark_wire", data)
