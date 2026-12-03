"""Record how the server reads the workspace folders of the client.

The Python server asks `roots/list` through the SDK session and turns the answer into paths in
`server_feedback._client_roots`. This recorder runs that function on a real `ServerSession` over a
real `Connection`. Only the channel to the client is a stand-in, so the SDK checks the answer
itself, with its own models. The sets are:

- `answers`: the `result` of a `roots/list` response and the paths that come out of it. The
  recorder runs each answer under all four handshake versions and requires the same paths from
  all of them, so the Rust port does not need to know the version.
- `capabilities`: a `capabilities` value of `initialize`. `valid` tells if the SDK accepts the
  request, and `asked` tells if the server then asks for the roots.
- `lines`: a line of input as the SDK reads it, and what it is: a request, a notification, a
  response, an error response or a line that is dropped. An error response without an
  identifier does nothing and is counted as dropped.
- `ids`: the identifier of a response and whether it finds the request with the identifier 1.

`lines` leaves out the identifiers that `serde_json` cannot hold as integers: those beyond 64
bits, and `-0`, which it reads as the float `-0.0`. A response with such an identifier finds no
request in either server, and `ids` has them.
"""

from __future__ import annotations

import asyncio
import json
import random
from types import SimpleNamespace
from typing import Any, cast

import mcp_types as types
from _util import isolate_config, write_vectors
from local_images_paths import uris
from mcp.server.connection import Connection
from mcp.server.session import ServerSession
from mcp.shared.dispatcher import coerce_request_id
from mcp.shared.exceptions import MCPError, NoBackChannelError
from pydantic import ValidationError

isolate_config()

from ai_intervention_agent import server_feedback  # noqa: E402

VERSIONS = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"]
ROOTS = {"roots": {}}


class Answering:
    """The channel to the client: it answers every request with what the case holds."""

    def __init__(self, answer: Any = None, failure: Exception | None = None) -> None:
        self.answer = answer
        self.failure = failure
        self.calls: list[tuple[str, Any]] = []

    async def send_raw_request(self, method: str, params: Any, opts: Any = None) -> Any:
        self.calls.append((method, params))
        if self.failure is not None:
            raise self.failure
        return self.answer

    async def notify(self, method: str, params: Any, opts: Any = None) -> None:
        return None


async def ask(
    channel: Answering, version: str, capabilities: dict[str, Any]
) -> list[str]:
    """`_client_roots` for a client that declared `capabilities`, as strings."""
    connection = Connection(cast(Any, channel), protocol_version=version)
    connection.client_capabilities = types.ClientCapabilities.model_validate(
        capabilities, by_name=False
    )
    session = ServerSession(cast(Any, None), connection)
    ctx = SimpleNamespace(session=session)
    roots = await server_feedback._client_roots(cast(Any, ctx))
    return [str(path) for path in roots]


# --- the answers -------------------------------------------------------------------------------


def hand_answers() -> list[Any]:
    root = {"uri": "file:///work/a"}
    return [
        {},
        {"roots": []},
        {"roots": None},
        {"roots": {}},
        {"roots": "file:///a"},
        {"roots": 5},
        {"roots": [None]},
        {"roots": [[]]},
        {"roots": ["file:///a"]},
        {"roots": [{}]},
        {"roots": [{"name": "n"}]},
        {"roots": [{"uri": None}]},
        {"roots": [{"uri": 5}]},
        {"roots": [{"uri": ["file:///a"]}]},
        {"roots": [{"uri": {}}]},
        {"roots": [{"uri": ""}]},
        {"roots": [root]},
        {"roots": [root, root]},
        {"roots": [root, {"uri": "file:///work/b"}]},
        {"roots": [{"uri": "file:///work/b"}, root]},
        {"roots": [root, {"uri": "http://example.com/x"}]},
        {"roots": [{"uri": "http://example.com/x"}, root]},
        {"roots": [root, {"uri": "file://host/share"}]},
        {"roots": [{"uri": "file://host/share"}, root]},
        {"roots": [root, {"uri": "file://localhost/work/b"}]},
        {"roots": [root, {"uri": 5}]},
        {"roots": [root, None]},
        {"roots": [root, {}]},
        {"roots": [root, {"uri": "x"}]},
        {"roots": [root, {"uri": "/work/b"}]},
        {"roots": [root, {"uri": "file:///work/b", "name": 5}]},
        {"roots": [root, {"uri": "file:///work/b", "name": None}]},
        {"roots": [root, {"uri": "file:///work/b", "name": ""}]},
        {"roots": [root, {"uri": "file:///work/b", "name": ["x"]}]},
        {"roots": [root, {"uri": "file:///work/b", "_meta": {}}]},
        {"roots": [root, {"uri": "file:///work/b", "_meta": None}]},
        {"roots": [root, {"uri": "file:///work/b", "_meta": []}]},
        {"roots": [root, {"uri": "file:///work/b", "_meta": 5}]},
        {"roots": [root, {"uri": "file:///work/b", "extra": 1}]},
        {"roots": [root, {"uri": "file:///work/b", "uri2": "file:///c"}]},
        {"roots": [root], "_meta": {}},
        {"roots": [root], "_meta": None},
        {"roots": [root], "_meta": []},
        {"roots": [root], "_meta": 1},
        {"roots": [root], "_meta": "x"},
        {"roots": [root], "extra": 1},
        {"roots": [root], "nextCursor": "x"},
        {"roots": [root], "roots2": []},
        {"Roots": [root]},
        {"ROOTS": [root]},
        {"roots": [{"URI": "file:///work/a"}]},
        {"roots": [{"Uri": "file:///work/a"}]},
        {"roots": [root] * 20},
        {"roots": [{"uri": f"file:///work/r{n}"} for n in range(200)]},
        {"roots": [{"uri": f"file:///work/r{n}"} for n in range(1000)]},
        {"roots": [{"uri": "file:///work/a", "name": "n" * 5000}]},
        {"roots": [{"uri": "file:///" + "d/" * 2000}]},
        {"roots": [{"uri": "file:///work/" + "x" * 70000}]},
        {"roots": [{"uri": "file:///work/a"}, {"uri": "file:///work/a/"}]},
        {"roots": [{"uri": "file:///work/a"}, {"uri": "file:///work/a/../a"}]},
        {"roots": [{"uri": "file:///work/a/.."}]},
        {"roots": [{"uri": "file:///work/a/."}]},
        {"roots": [{"uri": "file:///"}]},
        {"roots": [{"uri": "file:///", "name": "root"}]},
        {"roots": [{"uri": "FILE:///work/a"}]},
        {"roots": [{"uri": "file:/work/a"}]},
        {"roots": [{"uri": "file:work/a"}]},
        {"roots": [{"uri": "  file:///work/a  "}]},
        {"roots": [{"uri": "\tfile:///work/a\n"}]},
        {"roots": [{"uri": "file:///work/a b"}]},
        {"roots": [{"uri": "file:///work/a%20b"}]},
        {"roots": [{"uri": "file:///work/\u00e9"}]},
        {"roots": [{"uri": "file:///work/%C3%A9"}]},
        {"roots": [{"uri": "file:///work/\U0001f600"}]},
        {"roots": [{"uri": "file:///work/a#frag"}]},
        {"roots": [{"uri": "file:///work/a?query"}]},
        {"roots": [{"uri": "file:///c:/work"}]},
        {"roots": [{"uri": "file:///C:/work"}]},
        {"roots": [{"uri": "file:///C|/work"}]},
        {"roots": [{"uri": "file://C:/work"}]},
        {"roots": [{"uri": "file:///work\\a"}]},
        {"roots": [{"uri": "file:///work/a%00b"}]},
        {"roots": [{"uri": "file:///work/a%2Fb"}]},
        {"roots": [{"uri": "file:///work/a%5Cb"}]},
        {"roots": [{"uri": "file://[::1]/work"}]},
        {"roots": [{"uri": "file://127.0.0.1/work"}]},
        {"roots": [{"uri": "file://localhost:80/work"}]},
        {"roots": [{"uri": "file://user@localhost/work"}]},
        {"roots": [{"uri": "file://%6Cocalhost/work"}]},
        {"roots": [{"uri": "file://LOCALHOST/work"}]},
        {"roots": [{"uri": "file://\u212a/work"}]},
        {"roots": [{"uri": "file://xn--nxasmq6b/work"}]},
        {"roots": [{"uri": "file://\u03b2\u03bf\u03bb\u03bf\u03c2/work"}]},
        {"roots": [{"uri": "file://a b/work"}]},
        {"roots": [{"uri": "file://a%20b/work"}]},
        {"roots": [{"uri": "file://[/work"}]},
        {"roots": [{"uri": "file://a:b/work"}]},
        {"roots": [{"uri": "file://0x7f.1/work"}]},
        {"roots": [{"uri": "file://1.2.3.4.5/work"}]},
        {"roots": [{"uri": "file://999.1.1.1/work"}]},
    ]


def random_answers() -> list[Any]:
    """Answers with several roots, drawn from the URI corpus, and a flaw now and then."""
    rng = random.Random(61)
    corpus = uris()
    cases: list[Any] = []
    for _ in range(300):
        roots: list[Any] = []
        for _ in range(rng.randint(0, 4)):
            roll = rng.random()
            if roll < 0.06:
                roots.append(rng.choice([None, 5, "file:///a", [], {}, {"name": "n"}]))
            elif roll < 0.12:
                roots.append(
                    {"uri": rng.choice([None, 5, [], {}]), "name": rng.choice(["n", 5])}
                )
            else:
                root: dict[str, Any] = {"uri": rng.choice(corpus)}
                if rng.random() < 0.3:
                    root["name"] = rng.choice(["n", "", None, 7, "\u00e9"])
                if rng.random() < 0.1:
                    root["_meta"] = rng.choice([{}, {"a": 1}, None, [], 3])
                roots.append(root)
        answer: dict[str, Any] = {"roots": roots}
        if rng.random() < 0.1:
            answer["_meta"] = rng.choice([{}, {"a": 1}, None, [], 3])
        cases.append(answer)
    return cases


def record_answers() -> list[dict[str, Any]]:
    answers = hand_answers()
    answers.extend({"roots": [{"uri": uri}]} for uri in uris())
    answers.extend(random_answers())
    cases = []

    async def run() -> None:
        for answer in answers:
            outs = []
            for version in VERSIONS:
                channel = Answering(answer)
                outs.append(await ask(channel, version, ROOTS))
                if channel.calls != [("roots/list", None)]:
                    raise SystemExit(f"the request was {channel.calls}")
            if any(out != outs[0] for out in outs):
                raise SystemExit(f"the version changes the result of {answer}: {outs}")
            cases.append({"result": answer, "out": outs[0]})

    asyncio.run(run())
    return cases


# --- the capabilities --------------------------------------------------------------------------

CAPABILITIES: list[Any] = [
    {},
    {"roots": {}},
    {"roots": {"listChanged": True}},
    {"roots": {"listChanged": False}},
    {"roots": {"listChanged": None}},
    {"roots": {"listChanged": "yes"}},
    {"roots": {"listChanged": "x"}},
    {"roots": {"listChanged": 1}},
    {"roots": {"listChanged": 2}},
    {"roots": {"listChanged": []}},
    # What pydantic reads as a boolean in lax mode, one case per rule.
    {"roots": {"listChanged": 0}},
    {"roots": {"listChanged": -1}},
    {"roots": {"listChanged": 0.0}},
    {"roots": {"listChanged": 1.0}},
    {"roots": {"listChanged": -0.0}},
    {"roots": {"listChanged": 2.0}},
    {"roots": {"listChanged": 0.5}},
    {"roots": {"listChanged": 1e20}},
    {"roots": {"listChanged": 2**63}},
    {"roots": {"listChanged": -(2**63)}},
    {"roots": {"listChanged": 10**30}},
    {"roots": {"listChanged": {}}},
    {"roots": {"listChanged": {"a": 1}}},
    {"roots": {"listChanged": [1]}},
    {"roots": {"listChanged": ""}},
    {"roots": {"listChanged": " "}},
    {"roots": {"listChanged": "0"}},
    {"roots": {"listChanged": "1"}},
    {"roots": {"listChanged": "2"}},
    {"roots": {"listChanged": "1.0"}},
    {"roots": {"listChanged": "t"}},
    {"roots": {"listChanged": "F"}},
    {"roots": {"listChanged": "Y"}},
    {"roots": {"listChanged": "n"}},
    {"roots": {"listChanged": "YES"}},
    {"roots": {"listChanged": "No"}},
    {"roots": {"listChanged": "oN"}},
    {"roots": {"listChanged": "OFF"}},
    {"roots": {"listChanged": "tRuE"}},
    {"roots": {"listChanged": "False"}},
    {"roots": {"listChanged": "true "}},
    {"roots": {"listChanged": " true"}},
    {"roots": {"listChanged": "maybe"}},
    {"roots": {"listChanged": "\uff54\uff52\uff55\uff45"}},
    {"roots": {"list_changed": "x"}},
    {"roots": {"extra": 1}},
    {"roots": None},
    {"roots": []},
    {"roots": True},
    {"roots": False},
    {"roots": 0},
    {"roots": 1},
    {"roots": ""},
    {"roots": "x"},
    {"roots": [{}]},
    {"sampling": {}},
    {"sampling": {}, "roots": {}},
    {"sampling": None, "roots": {}},
    {"elicitation": {}},
    {"elicitation": {"form": {}}, "roots": {}},
    {"experimental": {}},
    {"experimental": {"a": {}}},
    {"experimental": None},
    {"experimental": {"a": 1}},
    {"extensions": {}},
    {"extensions": {"x": {}}, "roots": {}},
    {"tasks": {}},
    {"unknown": 1},
    {"unknown": {}, "roots": {}},
    {"ROOTS": {}},
    {"Roots": {}},
    {"root": {}},
    {"roots ": {}},
    {" roots": {}},
    {"roots": {}, "roots2": {}},
]


def check_capabilities(raw: Any) -> dict[str, Any]:
    params = {
        "protocolVersion": "2025-06-18",
        "capabilities": raw,
        "clientInfo": {"name": "probe", "version": "1"},
    }
    try:
        parsed = types.InitializeRequestParams.model_validate(params, by_name=False)
    except ValidationError:
        return {"valid": False, "asked": False}
    channel = Answering({"roots": []})
    connection = Connection(cast(Any, channel), protocol_version="2025-06-18")
    connection.client_params = parsed
    session = ServerSession(cast(Any, None), connection)
    ctx = SimpleNamespace(session=session)
    asyncio.run(server_feedback._client_roots(cast(Any, ctx)))
    return {"valid": True, "asked": bool(channel.calls)}


def record_capabilities() -> list[dict[str, Any]]:
    return [{"capabilities": raw, **check_capabilities(raw)} for raw in CAPABILITIES]


# --- what fails to give roots ------------------------------------------------------------------


def record_failures() -> list[dict[str, Any]]:
    """An error response, and a connection that cannot carry a request, give no roots."""
    cases = []
    for name, failure in [
        ("error response", MCPError(-32601, "no roots")),
        ("error response with data", MCPError(-1, "x", {"a": 1})),
        ("no back channel", NoBackChannelError("roots/list")),
        ("runtime error", RuntimeError("x")),
    ]:
        out = asyncio.run(ask(Answering(failure=failure), "2025-06-18", ROOTS))
        cases.append({"name": name, "out": out})
    return cases


# --- the lines of input ------------------------------------------------------------------------

MISSING = object()

LINE_FIELDS: dict[str, list[Any]] = {
    "jsonrpc": ["2.0", "1.0", 2, None, "2.0 ", "", True, ["2.0"]],
    "id": [
        1,
        "1",
        2,
        "x",
        0,
        -1,
        None,
        1.0,
        True,
        False,
        [],
        {},
        "\u0663",
        " 1 ",
        "",
        18446744073709551615,
        9223372036854775807,
        "1_0",
        "+1",
        2.5,
    ],
    "method": [
        "roots/list",
        "ping",
        "notifications/cancelled",
        "tools/call",
        "initialize",
        "",
        5,
        None,
        [],
        True,
    ],
    "params": [{}, None, [], 5, "x", {"a": 1}, {"requestId": 1}, True, [1]],
    "result": [{}, {"roots": []}, [], None, 5, "x", {"a": {"b": [1, 2]}}, True],
    "error": [
        {"code": -1, "message": "m"},
        {"code": -32601, "message": "m", "data": 1},
        {"code": 0, "message": ""},
        {"code": -1, "message": "m", "data": None},
        {"code": -1, "message": "m", "extra": 1},
        {"code": 5.5, "message": "m"},
        {"code": "x", "message": "m"},
        {"code": None, "message": "m"},
        {"code": [], "message": "m"},
        {"code": "5", "message": "m"},
        {"code": 5.0, "message": "m"},
        {"code": True, "message": "m"},
        {"code": " 5 ", "message": "m"},
        {"code": "5_0", "message": "m"},
        {"code": "+5", "message": "m"},
        {"code": "5.0", "message": "m"},
        {"code": 1e2, "message": "m"},
        {"code": "1e2", "message": "m"},
        {"code": "\uff15", "message": "m"},
        {"code": 1},
        {"message": "m"},
        {},
        [],
        None,
        "x",
        5,
        {"code": 1, "message": 5},
        {"code": 1, "message": None},
        {"code": 1, "message": ["m"]},
    ],
    "extra": [{"a": 1}, 1, None],
}

#: The chance that a field is left out, and that it takes its first, valid, value.
LEFT_OUT = 0.18
VALID = 0.5


def line_of(parts: dict[str, Any]) -> str:
    return json.dumps(parts, ensure_ascii=False, separators=(",", ":"))


def random_lines() -> list[str]:
    rng = random.Random(62)
    lines: list[str] = []
    for _ in range(4200):
        parts: dict[str, Any] = {}
        for name, values in LINE_FIELDS.items():
            roll = rng.random()
            if roll < LEFT_OUT:
                continue
            if roll < LEFT_OUT + VALID:
                parts[name] = values[0]
            else:
                parts[name] = rng.choice(values)
        lines.append(line_of(parts))
    return lines


def fixed_lines() -> list[str]:
    base: dict[str, Any] = {"jsonrpc": "2.0", "id": 1}
    lines = [
        "",
        " ",
        "\n",
        "null",
        "true",
        "5",
        '"x"',
        "[]",
        "[1]",
        "{}",
        "{",
        "}",
        "{]",
        "not json",
        '{"jsonrpc":"2.0"',
        '{"jsonrpc":"2.0","id":1,"result":{}} x',
        '{"jsonrpc":"2.0","id":1,"result":{}}  ',
        ' {"jsonrpc":"2.0","id":1,"result":{}}',
        '{"jsonrpc":"2.0","id":1,"result":{},"result":null}',
        '{"jsonrpc":"2.0","id":1,"id":2,"result":{}}',
        '{"jsonrpc":"2.0","id":1,"id":"x","result":{}}',
        '{"jsonrpc":"2.0","id":1e0,"result":{}}',
        '{"jsonrpc":"2.0","id":1E0,"result":{}}',
        '{"jsonrpc":"2.0","id":0.0,"result":{}}',
        '{"jsonrpc":"2.0","id":01,"result":{}}',
        '{"jsonrpc":"2.0","id":"\\u0031","result":{}}',
        '{"jsonrpc":"2.0","id":"\\ud800","result":{}}',
        '{"jsonrpc":"2.0","id":1,"result":{"a":"\\ud800"}}',
        '{"jsonrpc":"2.0","id":1,"result":{"roots":[{"uri":"file:///a\\u0000b"}]}}',
        '{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}',
        '{"jsonrpc":"2.0","method":"ping"}',
        '{"jsonrpc":"2.0","id":7,"method":"ping"}',
        '{"jsonrpc":"2.0","id":"7","method":"ping"}',
        '{"jsonrpc":"2.0","id":7,"method":"ping","params":null}',
        '{"jsonrpc":"2.0","id":7,"method":"ping","params":{}}',
        '{"jsonrpc":"2.0","id":7,"method":"ping","params":[]}',
        '{"jsonrpc":"2.0","id":7,"method":"ping","params":[],"result":{}}',
        '{"jsonrpc":"2.0","id":7,"method":"ping","params":5,"error":{"code":1,"message":"m"}}',
        '{"jsonrpc":"2.0","method":"ping","params":[],"result":{}}',
        '{"jsonrpc":"2.0","method":"ping","result":{}}',
        '{"jsonrpc":"2.0","method":"ping","id":null}',
        '{"jsonrpc":"2.0","method":"ping","id":null,"result":{}}',
        '{"jsonrpc":"2.0","method":"ping","id":1.5}',
        '{"jsonrpc":"2.0","method":"ping","id":[]}',
    ]
    for result in [{}, {"roots": []}, {"roots": [{"uri": "file:///a"}]}]:
        lines.append(line_of({**base, "result": result}))
    for error in [{"code": -1, "message": "m"}, {"code": 1, "message": "m", "data": 1}]:
        lines.append(line_of({**base, "error": error}))
        lines.append(line_of({**base, "result": {}, "error": error}))
        lines.append(line_of({**base, "result": {"a": 1}, "error": error}))
        lines.append(line_of({**base, "result": None, "error": error}))
        lines.append(line_of({**base, "result": [], "error": error}))
        lines.append(line_of({**base, "method": "x", "error": error}))
        lines.append(line_of({**base, "method": "x", "params": {}, "error": error}))
        lines.append(line_of({**base, "method": "x", "result": {}, "error": error}))
        lines.append(line_of({**base, "method": "x", "params": {}, "result": {}}))
        lines.append(line_of({**base, "method": "x", "result": {}}))
        lines.append(line_of({**base, "method": 5, "result": {}}))
        lines.append(line_of({**base, "method": None, "error": error}))
        lines.append(line_of({"jsonrpc": "2.0", "id": None, "error": error}))
        lines.append(line_of({"jsonrpc": "2.0", "error": error}))
        lines.append(line_of({"jsonrpc": "2.0", "method": "x", "error": error}))
    return lines


def python_kind(line: str) -> list[Any]:
    """What the SDK makes of one line of input."""
    try:
        message = types.jsonrpc_message_adapter.validate_json(line, by_name=False)
    except ValidationError:
        return ["dropped"]
    if isinstance(message, types.JSONRPCRequest):
        return ["request", message.id, message.method, message.params]
    if isinstance(message, types.JSONRPCNotification):
        return ["notification", message.method, message.params]
    if isinstance(message, types.JSONRPCResponse):
        return ["response", message.id, message.result]
    if message.id is None:
        return ["dropped"]
    return ["error", message.id]


def in_range(value: Any) -> bool:
    """Whether every identifier in a result is one that `serde_json` keeps as an integer."""
    return not (isinstance(value, int) and not -(2**63) <= value < 2**64)


def record_lines() -> list[dict[str, Any]]:
    seen: set[str] = set()
    cases = []
    for line in fixed_lines() + random_lines():
        if line in seen:
            continue
        seen.add(line)
        out = python_kind(line)
        if out[0] in {"request", "response", "error"} and not in_range(out[1]):
            continue
        cases.append({"line": line, "out": out})
    return cases


# --- the identifiers ---------------------------------------------------------------------------

IDS: list[str] = [
    "1",
    "2",
    "0",
    "-1",
    "01",
    "001",
    "+1",
    "-0",
    "1.0",
    "1e0",
    "true",
    "false",
    "null",
    "[]",
    "{}",
    "[1]",
    '"1"',
    '"01"',
    '"001"',
    '"+1"',
    '"-1"',
    '"1.0"',
    '"1e0"',
    '" 1"',
    '"1 "',
    '" 1 "',
    '"\\t1\\n"',
    '"\\u00a01"',
    '"\\u20031\\u2003"',
    '"\\u30001"',
    '"\\u001f1"',
    '"1_0"',
    '"1__0"',
    '"_1"',
    '"1_"',
    '"0_1"',
    '"1_000"',
    '"0x1"',
    '"0b1"',
    '"0o1"',
    '"1L"',
    '""',
    '" "',
    '"x"',
    '"id"',
    '"\\u0661"',
    '"\\u0663"',
    '"\\uff11"',
    '"\\u00b9"',
    '"\\u2460"',
    '"\\u0967"',
    '"\\u1811"',
    '"\\u1d7d9"',
    '"\\ud835\\udfd9"',
    '"\\u0031\\u0661"',
    '"1" ',
    '"1\\u0000"',
    '"\\u00001"',
    '"1.5"',
    '"inf"',
    '"nan"',
    '"' + "0" * 400 + '1"',
    '"' + "1" * 400 + '"',
    '"1' + "0" * 30 + '"',
    "1" + "0" * 30,
    "9223372036854775807",
    "9223372036854775808",
    "18446744073709551615",
    "18446744073709551616",
    "-9223372036854775808",
    "-9223372036854775809",
    '"9223372036854775807"',
    '"9223372036854775808"',
    '"-9223372036854775808"',
    '"0000000000000000000000000000000001"',
    '"+0000000000000000000000000000000001"',
]


def python_matches(id_text: str) -> bool:
    """Whether a response with this identifier would find the request with the identifier 1."""
    line = '{"jsonrpc":"2.0","id":' + id_text + ',"result":{}}'
    try:
        message = types.jsonrpc_message_adapter.validate_json(line, by_name=False)
    except ValidationError:
        return False
    if not isinstance(message, types.JSONRPCResponse):
        return False
    pending: dict[Any, bool] = {1: True}
    return pending.get(coerce_request_id(message.id)) is not None


def record_ids() -> list[dict[str, Any]]:
    cases = []
    for text in IDS:
        try:
            json.loads(text)
        except ValueError:
            continue
        cases.append({"id": text, "out": python_matches(text)})
    return cases


def main() -> None:
    write_vectors(
        "local_images_roots",
        {
            "answers": record_answers(),
            "capabilities": record_capabilities(),
            "failures": record_failures(),
            "lines": record_lines(),
            "ids": record_ids(),
        },
    )


if __name__ == "__main__":
    main()
