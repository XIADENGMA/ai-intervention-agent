"""Record the checks that the service manager makes on the Web UI over HTTP.

The manager asks four questions of the program on the port. Is it this service
(`_is_this_web_ui`), which release is it (`_reported_version`), does it hold a task
(`_no_task_is_open`), and did the other MCP processes let go of it (`_others_still_use_web_ui`).
`_body_preview` writes the first characters of a body for a log line. `update_web_content` is the
old call that pushes a prompt to the page, with one error code for each answer.

Responses are real `httpx.Response` objects, so the decoding of the body and the reading of the
JSON are the ones of the baseline. The logger of the module is a stand-in that keeps the level
and the text of each call. A request that is sent is a stub that keeps what it was given.
"""

from __future__ import annotations

import base64
import random
from typing import Any
from unittest import mock

import httpx
from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import service_manager as sm  # noqa: E402
from ai_intervention_agent.exceptions import AIAgentError  # noqa: E402

HOST = "127.0.0.1"
PORT = 8080
TIMEOUT = 30
OURS = ["1.9.2", "1.10.0", "", "unknown"]


class Lines:
    """A stand-in for the logger of `service_manager` that keeps the level and the text."""

    def __init__(self) -> None:
        self.calls: list[list[str]] = []

    def __getattr__(self, level: str) -> Any:
        def log(message: str, *args: object, **_kwargs: object) -> None:
            self.calls.append([level, message % args if args else message])

        return log


def config() -> Any:
    return sm.WebUIConfig.model_construct(host=HOST, port=PORT, timeout=TIMEOUT)


def body_fields(body: str | bytes) -> dict[str, Any]:
    """A body as a vector field: text when it is text, base64 for bytes that are not UTF-8."""
    if isinstance(body, bytes):
        return {"body_b64": base64.b64encode(body).decode("ascii")}
    return {"body": body}


def response_of(case: dict[str, Any]) -> httpx.Response:
    if "body_b64" in case:
        content = base64.b64decode(case["body_b64"])
    else:
        content = case["body"].encode("utf-8")
    return httpx.Response(
        case["status"], content=content, headers=case.get("headers") or {}
    )


def reply(status: int, body: str | bytes, **extra: Any) -> dict[str, Any]:
    return {"status": status, **body_fields(body), **extra}


HEALTH_TEXTS = [
    '{"status":"ok"}',
    '{"status":"ok","version":"1.9.2"}',
    '{"status": "ok", "version": "1.8.0"}',
    '{"status":"ok","version":"1.10.0"}',
    '{"status":"ok","version":"unknown"}',
    '{"status":"ok","version":""}',
    '{"status":"ok","version":5}',
    '{"status":"ok","version":null}',
    '{"status":"ok","version":["1.9.2"]}',
    '{"version":"1.8.0","status":"ok"}',
    '{"status":"ok","status":"bad"}',
    '{"status":"bad","status":"ok"}',
    ' \n{"status":"ok"}\t ',
    '{"status":"OK"}',
    '{"status":"ok "}',
    '{"status":true}',
    '{"status":1}',
    '{"status":null}',
    '{"status":["ok"]}',
    '{"status":{"ok":1}}',
    '{"status":"o\\u006b"}',
    '{"status":"ok","note":"\\ud800"}',
    '{"other":"ok"}',
    "{}",
    "[]",
    '[{"status":"ok"}]',
    '"ok"',
    "null",
    "5",
    "true",
    "",
    " ",
    "ok",
    "not json",
    '{"status":"ok"',
    '{"status":"ok"}}',
    '{"status":"ok"} {"status":"ok"}',
    "{'status': 'ok'}",
    "<!doctype html><html><head><title>Vite App</title></head><body>"
    '<div id="root"></div><script type="module" src="/src/main.tsx"></script>'
    "</body></html>",
    "<html><body>It's alive</body></html>",
    '{"detail": "Not Found"}',
    '{"status":"ok","version":"中文 😀"}',
    '{"status":"ok","version":"it\'s"}',
    '{"status":"ok","extra":{"deep":[1,[2,[3]]]}}',
    '{"status":"ok","n":-0}',
    '{"status":"ok","n":1e2}',
]

# The same health answer in the encodings that `json.loads` tells apart from the first bytes, and
# bytes that are not text.
HEALTH_JSON = '{"status":"ok","version":"1.8.0"}'
ENCODED_TEXTS: list[bytes] = [
    HEALTH_JSON.encode("utf-8-sig"),
    HEALTH_JSON.encode("utf-16"),
    HEALTH_JSON.encode("utf-16-le"),
    HEALTH_JSON.encode("utf-16-be"),
    HEALTH_JSON.encode("utf-32"),
    HEALTH_JSON.encode("utf-32-le"),
    HEALTH_JSON.encode("utf-32-be"),
    '{"status":"ok"}'.encode("utf-16-le"),
    b'{"status":"ok","version":"\xff"}',
    b'{"status":"ok","note":"\xe4\xb8"}',
    b'{"status":"ok","note":"\xed\xa0\x80"}',
    b"\xef\xbb\xbf",
    b"\xff\xfe",
    b"\x00",
    b"\x00\x00",
    b"{\x00",
]

STATUSES = [200, 200, 200, 201, 204, 301, 401, 404, 500, 503]


def preview_bodies() -> list[str | bytes]:
    out: list[str | bytes] = [
        "",
        " ",
        "\n\t \x0b\x0c\x1c\u00a0\u3000",
        "<html>",
        "it's",
        'say "hi"',
        "it's \"both\" 'ways'",
        "ok",
        "x" * 79,
        "x" * 80,
        "x" * 81,
        "x" * 82,
        "中" * 80,
        "中" * 81,
        "\U0001f600" * 80,
        "\U0001f600" * 81,
        " " + "x" * 80 + " ",
        "x" * 80 + "  ",
        "x" * 79 + "\u3000" + "y",
        "\x00",
        "a\x00b",
        "tab\there",
        "line\nbreak",
        "back\\slash",
        "é" + "\u0301",
        "\u2028\u2029\u0085",
        "\u200b\u200d\ufeff",
        "\U0010ffff",
        "\U000e0001",
        "\ud7ff\ue000",
        "\x7f\x80\x9f\xa0\xad",
        *ENCODED_TEXTS,
    ]
    out += tricky_strings(2001, 160, 40)
    out += tricky_strings(2002, 40, 120)
    return out


def previews() -> list[dict[str, Any]]:
    out = []
    for body in preview_bodies():
        case = reply(200, body)
        out.append({**case, "out": sm._body_preview(response_of(case))})
    return out


def versions() -> list[dict[str, Any]]:
    out = []
    bodies: list[str | bytes] = [*HEALTH_TEXTS, *ENCODED_TEXTS]
    for body in bodies:
        case = reply(200, body)
        out.append({**case, "out": sm._reported_version(response_of(case))})
    return out


def verdicts() -> list[dict[str, Any]]:
    rng = random.Random(2003)
    bodies: list[str | bytes] = [*HEALTH_TEXTS, *ENCODED_TEXTS]
    cases: list[tuple[dict[str, Any], bool, str]] = []
    for body in bodies:
        for warn in (True, False):
            cases.append((reply(200, body), warn, rng.choice(OURS)))
    for status in STATUSES:
        for body in (HEALTH_TEXTS[1], "", "<html>"):
            cases.append((reply(status, body if status != 204 else ""), True, "1.9.2"))
    # The same answer with every version of this process.
    for ours in OURS:
        for body in (
            HEALTH_TEXTS[0],
            HEALTH_TEXTS[1],
            HEALTH_TEXTS[2],
            HEALTH_TEXTS[6],
        ):
            cases.append((reply(200, body), True, ours))
    for body in tricky_strings(2004, 120, 60):
        cases.append((reply(200, body), rng.random() < 0.5, "1.9.2"))
    out = []
    for case, warn, ours in cases:
        lines = Lines()
        sm.reset_web_ui_check_memory_for_testing()
        with (
            mock.patch.object(sm, "_own_version", return_value=ours),
            mock.patch.object(sm, "logger", lines),
        ):
            verdict = sm._is_this_web_ui(
                response_of(case), config(), warn_about_version=warn
            )
        sm.reset_web_ui_check_memory_for_testing()
        out.append(
            {**case, "warn": warn, "ours": ours, "out": verdict, "lines": lines.calls}
        )
    return out


def leases() -> list[dict[str, Any]]:
    answers: list[Any] = [
        None,
        [],
        [1],
        "leases",
        5,
        True,
        {},
        {"status": "ok"},
        {"leases": None},
        {"leases": 0},
        {"leases": 1},
        {"leases": 2},
        {"leases": 30},
        {"leases": 1000000},
        {"leases": -1},
        {"leases": -1000},
        {"leases": True},
        {"leases": False},
        {"leases": 0.0},
        {"leases": 1.0},
        {"leases": 2.5},
        {"leases": "1"},
        {"leases": "0"},
        {"leases": []},
        {"leases": [1]},
        {"leases": {"a": 1}},
        {"status": "ok", "leases": 3, "exiting": False},
        {"status": "ok", "leases": 0, "exiting": True},
        {"lease": 3},
        {"Leases": 3},
        {"leases": 9223372036854775807},
    ]
    return [
        {"in": answer, "out": sm._others_still_use_web_ui(answer)} for answer in answers
    ]


def tasks_bodies() -> list[str]:
    rng = random.Random(2005)
    zero = '{"total":0,"pending":0,"active":0,"completed":0}'
    out = [
        f'{{"success":true,"tasks":[],"stats":{zero}}}',
        f'{{"success":true,"tasks":[],"stats":{zero},"extra":[1,2]}}',
        f'{{"success":true,"tasks":[{{"task_id":"a"}}],"stats":{zero}}}',
        '{"success":true,"tasks":[],"stats":{"total":1,"pending":0,"active":0,"completed":0}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":1,"active":0,"completed":0}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":0,"active":1,"completed":0}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":0,"active":0,"completed":1}}',
        '{"success":true,"tasks":[],"stats":{"total":-1,"pending":0,"active":0,"completed":0}}',
        '{"success":true,"tasks":[],"stats":{"total":-0,"pending":0,"active":0,"completed":0}}',
        '{"success":true,"tasks":[],"stats":{"total":0.0,"pending":0,"active":0,"completed":0}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":0,"active":0,"completed":false}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":0,"active":0,"completed":true}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":0,"active":0,"completed":"0"}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":0,"active":0,"completed":null}}',
        '{"success":true,"tasks":[],"stats":{"total":0,"pending":0,"active":0}}',
        '{"success":true,"tasks":[],"stats":{}}',
        '{"success":true,"tasks":[],"stats":[]}',
        '{"success":true,"tasks":[],"stats":null}',
        '{"success":true,"tasks":[],"stats":"x"}',
        f'{{"success":true,"tasks":{{}},"stats":{zero}}}',
        f'{{"success":true,"tasks":null,"stats":{zero}}}',
        f'{{"success":true,"tasks":"","stats":{zero}}}',
        f'{{"success":true,"stats":{zero}}}',
        '{"success":true,"tasks":[]}',
        f'{{"success":false,"tasks":[],"stats":{zero}}}',
        f'{{"success":1,"tasks":[],"stats":{zero}}}',
        f'{{"success":"true","tasks":[],"stats":{zero}}}',
        f'{{"success":null,"tasks":[],"stats":{zero}}}',
        f'{{"tasks":[],"stats":{zero}}}',
        '["success",true]',
        "[]",
        "{}",
        "null",
        "true",
        '"text"',
        "5",
        "",
        " ",
        "not json",
        "<html></html>",
        f'{{"success":true,"tasks":[],"stats":{zero}',
    ]
    keys = ("total", "pending", "active", "completed")
    scalars = [
        "0",
        "0",
        "1",
        "-1",
        "5",
        "0.0",
        "1.5",
        "true",
        "false",
        "null",
        '"0"',
        "[]",
    ]
    for _ in range(240):
        success = rng.choice(["true"] * 9 + ["false", "1", "null", None])
        tasks = rng.choice(["[]"] * 6 + ['[{"a":1}]', "[null]", "{}", "null", None])
        stats_kind = rng.random()
        if stats_kind < 0.5:
            # A Web UI that answers in its own shape: zero counts, now and then one that is not.
            counts = dict.fromkeys(keys, "0")
            if rng.random() < 0.4:
                counts[rng.choice(keys)] = rng.choice(["1", "-1", "5"])
            stats = (
                "{"
                + ",".join(f'"{key}":{value}' for key, value in counts.items())
                + "}"
            )
        elif stats_kind < 0.85:
            stats = (
                "{"
                + ",".join(
                    f'"{key}":{rng.choice(scalars)}'
                    for key in keys
                    if rng.random() < 0.97
                )
                + "}"
            )
        else:
            stats = rng.choice(["{}", "[]", "null", '"x"', None])
        parts = []
        if success is not None:
            parts.append(f'"success":{success}')
        if tasks is not None:
            parts.append(f'"tasks":{tasks}')
        if stats is not None:
            parts.append(f'"stats":{stats}')
        rng.shuffle(parts)
        out.append("{" + ",".join(parts) + "}")
    return out


class Fetch:
    """A session that answers a GET with a response and keeps what it was asked."""

    def __init__(self, answer: httpx.Response) -> None:
        self.answer = answer
        self.asked: list[Any] = []

    def get(self, url: str, *, timeout: float | None = None) -> httpx.Response:
        self.asked.append([url, timeout])
        return self.answer


def idle() -> list[dict[str, Any]]:
    cases = [reply(200, body) for body in tasks_bodies()]
    good = tasks_bodies()[0]
    for status in (201, 202, 301, 401, 404, 500, 503):
        cases.append(reply(status, good))
        cases.append(reply(status, ""))
    out = []
    for case in cases:
        session: Any = Fetch(response_of(case))
        got = sm._no_task_is_open(session, f"http://{HOST}:{PORT}")
        out.append(
            {
                **case,
                "out": got,
                "asked": [
                    [url.removeprefix(f"http://{HOST}:{PORT}"), t]
                    for url, t in session.asked
                ],
            }
        )
    return out


def long_text(rng: random.Random, length: int) -> str:
    return "".join(rng.choice("abc 中é\n'\"\\") for _ in range(length))


class Post:
    """A session that keeps the request of a POST and answers it, or fails."""

    def __init__(self, answer: httpx.Response | Exception) -> None:
        self.answer = answer
        self.posted: dict[str, Any] | None = None

    def post(
        self, url: str, *, json: Any = None, timeout: float | None = None
    ) -> httpx.Response:
        self.posted = {"url": url, "json": json, "timeout": timeout}
        if isinstance(self.answer, Exception):
            raise self.answer
        return self.answer


def update_replies() -> list[dict[str, Any]]:
    rng = random.Random(2006)
    error_values = [
        '"boom"',
        '"unknown_error"',
        '""',
        "null",
        "false",
        "0",
        "7",
        "1.5",
        "true",
        '["a","b"]',
        "[]",
        '{"k":"v"}',
        '{"k":["it\'s","中"]}',
        '"it\'s"',
        '"say \\"hi\\""',
        '"\\u00e9\\u4e2d\\ud83d\\ude00"',
        '"line\\nbreak"',
    ]
    message_values = [
        '"why"',
        '""',
        "null",
        "0",
        "42",
        "false",
        '["x"]',
        '"中文消息 😀"',
        '"it\'s"',
    ]
    out: list[dict[str, Any]] = []
    # 200: the shapes of the answer.
    for body in (
        '{"status":"success"}',
        '{"status":"success","message":"ok"}',
        '{"status":"success","task_id":"a"}',
        '{"status":"success","status":"error"}',
        '{"status":"error"}',
        '{"status":"error","error":"bad","message":"worse"}',
        '{"status":"failed","error":"bad"}',
        '{"status":"Success"}',
        '{"status":"success "}',
        '{"status":true}',
        '{"status":1}',
        '{"status":null}',
        '{"success":true}',
        "{}",
        "[]",
        '["success"]',
        '"success"',
        "null",
        "true",
        "5",
        "5.5",
        "",
        " ",
        "ok",
        "not json",
        '{"status":"success"',
        "<html></html>",
    ):
        out.append(reply(200, body))
    for error in error_values:
        for message in message_values[:5]:
            out.append(
                reply(200, f'{{"status":"error","error":{error},"message":{message}}}')
            )
    for message in message_values:
        out.append(reply(200, f'{{"status":"error","message":{message}}}'))
    for error in error_values:
        out.append(reply(200, f'{{"status":"error","error":{error}}}'))
    # 400: a JSON refusal, and text.
    for error in error_values:
        for message in message_values[:5]:
            out.append(reply(400, f'{{"error":{error},"message":{message}}}'))
    for message in message_values:
        out.append(reply(400, f'{{"message":{message}}}'))
    for body in (
        '{"status":"error","error":"invalid_options","message":"too many"}',
        "{}",
        "[]",
        '["a"]',
        '"text"',
        "null",
        "5",
        "",
        "  \n ",
        "bad request",
        " padded text \n",
        "<html><body>400</body></html>",
        "x" * 499,
        "x" * 500,
        "x" * 501,
        "x" * 800,
        "中" * 501,
        "\U0001f600" * 501,
        "x" * 495 + "\u3000" * 10,
        '{"error":',
    ):
        out.append(reply(400, body))
    # 429: with and without a Retry-After.
    for retry in (None, "", "30", "0", "Wed, 21 Oct 2015 07:28:00 GMT", "abc def"):
        for body in (
            "",
            "slow down",
            "x" * 199,
            "x" * 200,
            "x" * 201,
            "中" * 250,
            "  \n  ",
            '{"error":"rate"}',
        ):
            extra = {} if retry is None else {"headers": {"Retry-After": retry}}
            out.append(reply(429, body, **extra))
    # The other statuses.
    for status in (
        404,
        500,
        501,
        502,
        503,
        504,
        599,
        401,
        403,
        405,
        409,
        413,
        415,
        418,
        422,
        201,
        202,
        302,
    ):
        for body in (
            "",
            "reason",
            " spaced ",
            "x" * 200,
            "x" * 201,
            "中" * 300,
            '{"error":"e"}',
        ):
            out.append(reply(status, body))
    # A few random mixes of text.
    for _ in range(60):
        status = rng.choice([200, 400, 429, 404, 500, 503, 418])
        out.append(reply(status, long_text(rng, rng.randint(0, 700))))
    return out


def update_inputs(rng: random.Random, index: int) -> dict[str, Any]:
    """What the caller passes, varied from one case to the next."""
    summaries = [
        "hello",
        "  padded  ",
        "中文 😀",
        "line1\nline2",
        "",
        "   ",
        "\u3000x\u3000",
        'it\'s "q"',
    ]
    option_sets: list[Any] = [
        None,
        [],
        ["a", "b"],
        [" x ", "", "  ", "y"],
        [
            {"label": "L", "default": True},
            {"text": "T"},
            {"value": "V", "selected": "yes"},
        ],
        [["a", True], ["b", 0], ["c"]],
        [5, None, 1.5, {}, []],
        ["z" * 600],
    ]
    return {
        "summary": rng.choice(summaries),
        "options": rng.choice(option_sets),
        "task_id": rng.choice([None, None, "task-1", "任务-é", "a b", ""]),
        "auto_resubmit_timeout": rng.choice([0, 240, 3600, -1, 1]),
        "index": index,
    }


def run_update(
    inputs: dict[str, Any], answer: httpx.Response | Exception
) -> dict[str, Any]:
    session = Post(answer)
    lines = Lines()
    with (
        mock.patch.object(sm, "create_http_session", return_value=session),
        mock.patch.object(sm, "logger", lines),
    ):
        try:
            sm.update_web_content(
                inputs["summary"],
                inputs["options"],
                inputs["task_id"],
                inputs["auto_resubmit_timeout"],
                config(),
            )
            outcome: dict[str, Any] = {"ok": True}
        except AIAgentError as exc:
            outcome = {
                "error": {
                    "class": type(exc).__name__,
                    "code": exc.code,
                    "message": str(exc),
                }
            }
    return {"out": outcome, "lines": lines.calls, "posted": session.posted}


def updates() -> list[dict[str, Any]]:
    rng = random.Random(2007)
    out = []
    for index, case in enumerate(update_replies()):
        inputs = update_inputs(rng, index)
        out.append(
            {"reply": case, "in": inputs, **run_update(inputs, response_of(case))}
        )
    return out


def failures() -> list[dict[str, Any]]:
    """The failures of a request, for the text that each one becomes."""
    rng = random.Random(2008)
    request = httpx.Request("POST", f"http://{HOST}:{PORT}/api/update")
    raised: list[tuple[str, str, Exception]] = [
        (
            "ConnectError",
            "[Errno 61] Connection refused",
            httpx.ConnectError("[Errno 61] Connection refused", request=request),
        ),
        (
            "ConnectError",
            "All connection attempts failed",
            httpx.ConnectError("All connection attempts failed", request=request),
        ),
        ("ConnectTimeout", "", httpx.ConnectTimeout("", request=request)),
        ("ReadTimeout", "", httpx.ReadTimeout("", request=request)),
        ("WriteTimeout", "", httpx.WriteTimeout("", request=request)),
        ("PoolTimeout", "", httpx.PoolTimeout("", request=request)),
        (
            "RemoteProtocolError",
            "Server disconnected without sending a response.",
            httpx.RemoteProtocolError(
                "Server disconnected without sending a response.", request=request
            ),
        ),
        (
            "ReadError",
            "[Errno 54] Connection reset by peer",
            httpx.ReadError("[Errno 54] Connection reset by peer", request=request),
        ),
        (
            "UnsupportedProtocol",
            "Request URL has an unsupported protocol",
            httpx.UnsupportedProtocol(
                "Request URL has an unsupported protocol", request=request
            ),
        ),
    ]
    out = []
    for kind, message, error in raised:
        inputs = update_inputs(rng, 0)
        out.append(
            {
                "kind": kind,
                "message": message,
                "in": inputs,
                **run_update(inputs, error),
            }
        )
    return out


def main() -> None:
    write_vectors(
        "service_client",
        {
            "constants": {"host": HOST, "port": PORT, "timeout": TIMEOUT},
            "preview": previews(),
            "version": versions(),
            "verdict": verdicts(),
            "leases": leases(),
            "idle": idle(),
            "update": updates(),
            "failures": failures(),
        },
    )


if __name__ == "__main__":
    main()
