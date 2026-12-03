"""Record how the 2026-07-28 era of the MCP server checks the params of a request.

A request of that era passes four checks before a handler runs, and a client reads the text of
the one that fails:

1. FastMCP checks `server/discover` as a whole `DiscoverRequest` of the monolith types. It then
   hands the params back as `model_dump(by_alias=True, exclude_none=True)`, so a null is gone
   when the next check looks.
2. The `RequestStateBoundary` of the SDK refuses any `requestState` that is not null, on
   `tools/call`, `resources/read` and `prompts/get`. The server mints no state, so no client
   can send a good one.
3. `validate_client_request` checks the method against the wire types of the version. A method
   that the version does not define is a KeyError, which becomes "Method not found".
4. The handler table is searched, and the params go through the monolith type of the handler.

This recorder runs the same steps on the same objects: the low-level server of the project
for the handler table and the SDK for the models. A case is a method and its params, with the
envelope already in place, since the envelope check comes before all of this and a scenario
covers it. The result is `OK`, `NOT_FOUND`, `STATE` or the text of the pydantic error. For `OK`
the case also holds the values that the server reads from the params afterwards.

The Rust port builds the same texts itself and must match them all.
"""

from __future__ import annotations

import itertools
import random
import warnings
from typing import Any

from _util import isolate_config, write_vectors

isolate_config()
warnings.simplefilter("ignore")

# The server module comes first: the order of the values in a pydantic `Literal` message depends
# on which module made the `Literal` first, and the server process imports in this order.
import mcp_types  # noqa: E402
from mcp.server.subscriptions import _honored_subset  # noqa: E402
from mcp_types import methods as sdk_methods  # noqa: E402
from pydantic import ValidationError  # noqa: E402

import ai_intervention_agent.server as server_module  # noqa: E402

VERSION = "2026-07-28"
PV = "io.modelcontextprotocol/protocolVersion"
CC = "io.modelcontextprotocol/clientCapabilities"
CI = "io.modelcontextprotocol/clientInfo"
LL = "io.modelcontextprotocol/logLevel"

LOW = server_module.mcp._mcp_server
STATE_METHODS = {"tools/call", "resources/read", "prompts/get"}


def run(method: str, params: dict[str, Any]) -> tuple[str, dict[str, Any] | None]:
    """The result of the four checks, and what the handler reads from params that pass."""
    if method == "server/discover":
        try:
            message = mcp_types.DiscoverRequest.model_validate(
                {"method": method, "params": params}, by_name=False
            )
        except ValidationError as error:
            return str(error), None
        discovered: Any = message.params
        params = discovered.model_dump(by_alias=True, mode="json", exclude_none=True)
    if method in STATE_METHODS and params.get("requestState") is not None:
        return "STATE", None
    try:
        sdk_methods.validate_client_request(method, VERSION, params)
    except KeyError:
        return "NOT_FOUND", None
    except ValidationError as error:
        return str(error), None
    entry = LOW.get_request_handler(method)
    if entry is None:
        return "NOT_FOUND", None
    try:
        typed: Any = entry.params_type.model_validate(params, by_name=False)
    except ValidationError as error:
        return str(error), None
    meta = typed.meta or {}
    read: dict[str, Any] = {"token": meta.get("progress_token"), "level": meta.get(LL)}
    if method in ("tools/call", "prompts/get"):
        read["name"] = typed.name
        read["arguments"] = typed.arguments
    elif method == "resources/read":
        read["uri"] = typed.uri
    elif method == "subscriptions/listen":
        # What the stream honors, which is also what its acknowledgement echoes.
        honored = _honored_subset(typed.notifications)
        read["notifications"] = honored.model_dump(by_alias=True, exclude_none=True)
    return "OK", read


def envelope(**extra: Any) -> dict[str, Any]:
    meta: dict[str, Any] = {PV: VERSION, CC: {}}
    meta.update(extra)
    return meta


TEXTS = ["x", "", "日本語", "q" * 80, 5, 1.5, True, None, [], ["a"], {}, {"a": 1}]
DICTS = [{}, {"a": 1}, {"a.b": [1, "x"]}, 5, "x", [], None, True]
FLAGS = [True, False, "yes", "no", "maybe", "TRUE", 0, 1, 2, 1.0, 1.5, [], {}, None]
TEXT_LISTS = [[], ["a"], ["a", "b"], [1], ["a", 2], ["a", None], "a", 5, {}, None]
STRING_MAPS = [
    {},
    {"a": "b"},
    {"a": 1},
    {"a": "b", "c": None},
    {"a.b": 1},
    {"a b": 1},
    [],
    "x",
    5,
    None,
]
TOKENS = [
    "t",
    "",
    5,
    0,
    -3,
    2.0,
    1.5,
    True,
    False,
    None,
    [],
    {},
    [1],
    {"a": 1},
    "5",
    1e3,
    2**62,
]
LEVELS = [
    "debug",
    "info",
    "notice",
    "warning",
    "error",
    "critical",
    "alert",
    "emergency",
    "loud",
    "",
    "INFO",
    5,
    True,
    None,
    [],
    {},
]
THEMES = ["light", "dark", "blue", "", 5, None, [], "Light"]
ACTIONS = ["accept", "cancel", "decline", "yes", "", 5, None, []]
ROLES = ["assistant", "user", "system", "", 5, None]
CURSORS = ["c", "", 5, 1.5, True, None, [], {}, ["a"], {"a": 1}]
ICON_LISTS = [
    [],
    [{"src": "a"}],
    [{"src": "a"}, {"src": "b", "sizes": ["32x32"]}],
    [5],
    [None],
    [{}],
    [{"src": 5}],
    [{"src": None}],
    [{"src": "a", "sizes": "32x32"}],
    [{"src": "a", "sizes": [1]}],
    [{"src": "a", "theme": "blue"}],
    [{"src": "a", "mimeType": 5}],
    [{"src": "a", "theme": None}],
    [{"src": "a"}, 5, {}],
    "icons",
    5,
    {},
    None,
]
TASKS = [
    {},
    {"ttl": 5},
    {"ttl": "5"},
    {"ttl": "x"},
    {"ttl": 1.5},
    {"ttl": 5.0},
    {"ttl": None},
    {"ttl": True},
    {"ttl": []},
    {"ttl": "1" * 5000},
    5,
    "x",
    [],
    None,
    {"other": 1},
]

# Where each kind of value can sit, as a path into the params, and the values to try there.
META_FIELDS: list[tuple[tuple[str, ...], list[Any]]] = [
    (("_meta", CC), [{}, {"roots": {}}, None, 5, [], "x", True]),
    (("_meta", CC, "roots"), DICTS),
    (("_meta", CC, "sampling"), [{}, {"context": {}, "tools": {}}, None, 5, [], "x"]),
    (("_meta", CC, "sampling", "context"), DICTS),
    (("_meta", CC, "sampling", "tools"), DICTS),
    (("_meta", CC, "elicitation"), [{}, {"form": {}, "url": {}}, None, 5, [], "x"]),
    (("_meta", CC, "elicitation", "form"), DICTS),
    (("_meta", CC, "elicitation", "url"), DICTS),
    (
        ("_meta", CC, "experimental"),
        [{}, {"a": {}}, {"a": 5}, {"a.b": 5}, {"a": None}, None, 5, [], "x"],
    ),
    (
        ("_meta", CC, "extensions"),
        [{}, {"a": {"b": 1}}, {"a": []}, {"x/y": "z"}, None, 5, [], "x"],
    ),
    (
        ("_meta", CI),
        [
            {"name": "n", "version": "1"},
            {},
            {"name": "n"},
            {"version": "1"},
            None,
            5,
            [],
            "x",
        ],
    ),
    (("_meta", CI, "name"), TEXTS),
    (("_meta", CI, "version"), TEXTS),
    (("_meta", CI, "title"), TEXTS),
    (("_meta", CI, "description"), TEXTS),
    (("_meta", CI, "websiteUrl"), TEXTS),
    (("_meta", CI, "website_url"), TEXTS),
    (("_meta", CI, "icons"), ICON_LISTS),
    (("_meta", LL), LEVELS),
    (("_meta", "progressToken"), TOKENS),
    (("_meta", "extra.key"), [1, None, "x", [], {"a": None}]),
]
# The fields of a request, for the methods that take a request-specific params.
LIST_FIELDS = [(("cursor",), CURSORS), (("zzz",), [1, None])]
CALL_FIELDS = [
    (("name",), TEXTS),
    (("arguments",), DICTS),
    (("arguments", "a.b"), [1, None, "x"]),
    (("requestState",), TEXTS),
    (("task",), TASKS),
    (("task", "ttl"), [5, "5", "x", 1.5, 5.0, None, True, [], "1" * 5000]),
    (
        ("inputResponses",),
        [{}, 5, [], "x", None, {"a": 5}, {"a": {}}, {"a": None}, {"a": []}],
    ),
]
READ_FIELDS = [
    (("uri",), TEXTS),
    (("requestState",), TEXTS),
    (("inputResponses",), [{}, 5, {"a": {}}]),
]
PROMPT_FIELDS = [
    (("name",), TEXTS),
    (("arguments",), STRING_MAPS),
    (("requestState",), TEXTS),
    (("inputResponses",), [{}, 5, {"a": {}}]),
]
LISTEN_FILTERS = [
    {},
    {"toolsListChanged": True},
    5,
    "x",
    [],
    None,
    {"unknown": 1},
    # The order of the keys in the request is not the order of the acknowledgement.
    {
        "resourceSubscriptions": ["u", "v"],
        "resourcesListChanged": True,
        "promptsListChanged": True,
        "toolsListChanged": True,
    },
    {"resourcesListChanged": 1, "promptsListChanged": "yes", "toolsListChanged": "on"},
    {
        "resourcesListChanged": 0,
        "promptsListChanged": "no",
        "toolsListChanged": False,
        "resourceSubscriptions": [],
    },
    {"promptsListChanged": True, "resourceSubscriptions": ["z"]},
    {
        "toolsListChanged": None,
        "promptsListChanged": None,
        "resourcesListChanged": None,
        "resourceSubscriptions": None,
    },
]
LISTEN_FIELDS = [
    (("notifications",), LISTEN_FILTERS),
    (("notifications", "toolsListChanged"), FLAGS),
    (("notifications", "promptsListChanged"), FLAGS),
    (("notifications", "resourcesListChanged"), FLAGS),
    (("notifications", "resourceSubscriptions"), TEXT_LISTS),
]
COMPLETE_FIELDS = [
    (
        ("ref",),
        [
            {"type": "ref/prompt", "name": "p"},
            {"type": "ref/resource", "uri": "u"},
            {},
            5,
            None,
            [],
            "x",
            {"type": "ref/other"},
            {"type": "ref/prompt"},
            {"type": "ref/resource"},
            {"name": 5, "type": "ref/prompt"},
        ],
    ),
    (("ref", "type"), ["ref/prompt", "ref/resource", "ref/x", 5, None, ""]),
    (("ref", "name"), TEXTS),
    (("ref", "uri"), TEXTS),
    (("ref", "title"), TEXTS),
    (
        ("argument",),
        [
            {"name": "a", "value": "b"},
            {},
            5,
            None,
            [],
            "x",
            {"name": "a"},
            {"value": "b"},
        ],
    ),
    (("argument", "name"), TEXTS),
    (("argument", "value"), TEXTS),
    (("context",), [{}, {"arguments": {"a": "b"}}, 5, None, [], "x"]),
    (("context", "arguments"), STRING_MAPS),
]
INPUT_ENTRIES = [
    {"action": "accept"},
    {
        "action": "accept",
        "content": {"a": 1, "b": ["x"], "c": None, "d": 1.5, "e": True},
    },
    {"action": "accept", "content": {"a": {}}},
    {"action": "accept", "content": []},
    {"action": 5},
    {"roots": []},
    {"roots": [{"uri": "file:///x"}]},
    {"roots": [{"uri": 5}]},
    {"roots": [{}]},
    {"roots": [5]},
    {"roots": "x"},
    {"roots": [{"uri": "u", "name": 5}]},
    {"content": {"type": "text", "text": "t"}, "model": "m", "role": "user"},
    {"content": {"type": "text", "text": "t"}, "model": 5, "role": "tool"},
    {"model": "m", "role": "user"},
    {"model": "m"},
    {
        "content": {"type": "text", "text": "t"},
        "model": "m",
        "role": "user",
        "stopReason": 5,
    },
    {"action": "accept", "roots": []},
    {"unknown": 1},
]

BASE_PARAMS: dict[str, dict[str, Any]] = {
    "tools/list": {},
    "resources/list": {},
    "resources/templates/list": {},
    "prompts/list": {},
    "server/discover": {},
    "tools/call": {"name": "interactive_feedback", "arguments": {"message": "hi"}},
    "resources/read": {"uri": "aiia://server/info"},
    "prompts/get": {"name": "p"},
    "subscriptions/listen": {"notifications": {"toolsListChanged": True}},
    "completion/complete": {
        "ref": {"type": "ref/prompt", "name": "p"},
        "argument": {"name": "a", "value": "b"},
    },
}
METHOD_FIELDS: dict[str, list[tuple[tuple[str, ...], list[Any]]]] = {
    "tools/list": LIST_FIELDS,
    "resources/list": LIST_FIELDS,
    "resources/templates/list": LIST_FIELDS,
    "prompts/list": LIST_FIELDS,
    "server/discover": [(("zzz",), [1, None]), (("cursor",), CURSORS)],
    "tools/call": CALL_FIELDS,
    "resources/read": READ_FIELDS,
    "prompts/get": PROMPT_FIELDS,
    "subscriptions/listen": LISTEN_FIELDS,
    "completion/complete": COMPLETE_FIELDS,
}
# These methods are not part of the 2026-07-28 wire. Their params are never looked at.
UNDEFINED_METHODS = [
    "ping",
    "logging/setLevel",
    "resources/subscribe",
    "resources/unsubscribe",
    "initialize",
    "roots/list",
    "sampling/createMessage",
    "elicitation/create",
    "tasks/get",
    "nope/x",
    "",
    "Tools/List",
    "tools/list ",
    "notifications/initialized",
    "server/discover/",
]


class _Missing:
    """Marks a field that an edit takes away."""


_MISSING = _Missing()


def put(root: dict[str, Any], path: tuple[str, ...], value: Any) -> bool:
    """Set `value` at `path`, making the dictionaries on the way. False when a step is no dictionary."""
    node: Any = root
    for step in path[:-1]:
        child = node.get(step) if isinstance(node, dict) else None
        if not isinstance(child, dict):
            if (
                step in node
                and node[step] is not None
                and not isinstance(node[step], dict)
            ):
                return False
            child = {}
            node[step] = child
        node = child
    node[path[-1]] = value
    return True


def build(
    method: str, edits: list[tuple[tuple[str, ...], Any]]
) -> dict[str, Any] | None:
    import copy

    params = copy.deepcopy(BASE_PARAMS[method])
    params["_meta"] = envelope()
    for path, value in edits:
        if value is not _MISSING:
            value = copy.deepcopy(value)
        if value is _MISSING:
            node: Any = params
            for step in path[:-1]:
                node = node.get(step) if isinstance(node, dict) else None
            if isinstance(node, dict):
                node.pop(path[-1], None)
            continue
        if not put(params, path, value):
            return None
    return params


def cases() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    seen: set[str] = set()

    def add(method: str, params: dict[str, Any] | None) -> None:
        if params is None:
            return
        import json

        key = method + json.dumps(params, sort_keys=False)
        if key in seen:
            return
        seen.add(key)
        result, read = run(method, params)
        case: dict[str, Any] = {"method": method, "in": params, "out": result}
        if read is not None:
            case["read"] = read
        out.append(case)

    rng = random.Random(2026_07_28)
    for method in BASE_PARAMS:
        add(method, build(method, []))
        fields = META_FIELDS + METHOD_FIELDS[method]
        # One edit at a time: each field with each value, and each field taken away.
        for path, values in fields:
            for value in values:
                add(method, build(method, [(path, value)]))
            add(method, build(method, [(path, _MISSING)]))
        # Two and three edits at once, so that the errors of several fields come in one text.
        for _ in range(
            260 if method in ("tools/call", "server/discover", "tools/list") else 120
        ):
            count = rng.choice([2, 2, 3])
            picks = rng.sample(fields, count)
            edits = [(path, rng.choice([*values, _MISSING])) for path, values in picks]
            add(method, build(method, edits))
        # Every entry of inputResponses, on its own, for the methods that take them.
        if method in ("tools/call", "resources/read", "prompts/get"):
            for entry in INPUT_ENTRIES:
                add(method, build(method, [(("inputResponses",), {"k": entry})]))
            for first, second in itertools.islice(
                itertools.product(INPUT_ENTRIES, repeat=2), 0, 400, 7
            ):
                add(
                    method,
                    build(method, [(("inputResponses",), {"a": first, "b.c": second})]),
                )
    for method in UNDEFINED_METHODS:
        for params in (
            {"_meta": envelope()},
            {"_meta": envelope(), "name": 5},
            {"_meta": envelope(progressToken=None)},
        ):
            result, read = run(method, params)
            out.append({"method": method, "in": params, "out": result})
    return out


if __name__ == "__main__":
    data = cases()
    counts: dict[str, int] = {}
    for case in data:
        key = case["out"] if case["out"] in ("OK", "NOT_FOUND", "STATE") else "error"
        counts[key] = counts.get(key, 0) + 1
    print(counts)
    write_vectors(
        "mcp_modern_params",
        {
            "about": "Params of requests of the 2026-07-28 era after the envelope check: the result of the checks "
            "(OK, NOT_FOUND, STATE or the text of the pydantic error) and what the handler reads.",
            "cases": data,
        },
    )
