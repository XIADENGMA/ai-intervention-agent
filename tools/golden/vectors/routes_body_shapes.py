"""Record the nine routes that read a JSON body, for every body that is not a JSON object.

`tests/test_request_body_shapes_r789.py` sends twelve bodies to nine routes of the real Web UI.
Five routes need a body and answer 400 for a body that is no object. Four routes take an optional
body and treat such a body as no body. This recorder plays the same twelve bodies on the same nine
routes through the Flask test client, and writes what each route answers. The replay in
`crates/ai-intervention-agent/tests/vectors_routes_body_shapes.rs` sends them to the Rust router.

Sets:

- `shapes`: the twelve bodies. A body is `b64`, or `repeat` for the nesting that no vector can
  hold as text: `[open, count, close, count]` is `open * count + close * count`.
- `calls`: one call for each route and each body. The output has the status, the media type, the
  text of the answer and `changed`, which says whether any setting of the config differs after the
  call. A refused body must not reach the config.
- `sequence`: calls on the language route, in order. Each output also has the language that the
  config holds afterwards. It shows that a refused body never resets the language, that a body
  which is an object still means what it meant, and that a refused body does not spoil the
  request that follows it.
- `objects`: calls with a body that is a JSON object on the four routes where the object still
  reaches the handler.

The editor of the open route is a stub, so no program starts. The notification switch of the
config is off, so the self-test sends nothing. The recorder reads no real config. The path of the
config file is written as `<config>` in the text of an answer.

Decision D1 is left out on purpose: no body holds NaN, Infinity or an integer over 64 bits.
"""

from __future__ import annotations

import base64
import json
import sys
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

CONFIG_DIR = isolate_config()
CONFIG_FILE = CONFIG_DIR / "config.toml"
CONFIG_FILE.write_text("[notification]\nenabled = false\n", encoding="utf-8")

from ai_intervention_agent.config_manager import get_config  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402

TASK_ID = "r789-task"
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
NESTING = 100_000

STRICT_ROUTES = [
    "/api/update-language",
    "/api/update-notification-config",
    "/api/update-feedback-config",
    "/api/notify-new-tasks",
    "/api/test-bark",
]
LENIENT_ROUTES = [
    "/api/system/log-level",
    "/api/system/open-config-file",
    "/api/system/notifications/test",
    f"/api/tasks/{TASK_ID}/extend",
]

# (name, content type, body). The first seven cannot be read as JSON. The last five are JSON
# that is no object.
SHAPES: list[tuple[str, str | None, bytes | list[Any]]] = [
    ("no-body-no-content-type", None, b""),
    ("empty-json-body", "application/json", b""),
    ("truncated", "application/json", b"{"),
    ("plain-text", "text/plain", b"hello"),
    ("json-sent-as-text", "text/plain", b'{"language": "en"}'),
    ("utf16-bytes", "application/json", b"\xff\xfe\x00"),
    ("over-nested", "application/json", ["[", NESTING, "]", NESTING]),
    ("string", "application/json", b'"s"'),
    ("number", "application/json", b"123"),
    ("boolean", "application/json", b"true"),
    ("null", "application/json", b"null"),
    ("array", "application/json", b"[1]"),
]


def body_bytes(body: bytes | list[Any]) -> bytes:
    if isinstance(body, bytes):
        return body
    open_, opens, close, closes = body
    return open_.encode() * opens + close.encode() * closes


def body_json(body: bytes | list[Any]) -> dict[str, Any]:
    """How a vector holds a body: the bytes in base64, or the nesting as a recipe."""
    if isinstance(body, bytes):
        return {"b64": base64.b64encode(body).decode()}
    return {"repeat": body}


def shape_json(shape: tuple[str, str | None, bytes | list[Any]]) -> dict[str, Any]:
    name, content_type, body = shape
    return {"name": name, "content_type": content_type, **body_json(body)}


def make_client() -> Any:
    ui = WebFeedbackUI(
        prompt="r789", task_id=TASK_ID, auto_resubmit_timeout=0, port=19789
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


def settings() -> str:
    return json.dumps(get_config().get_all(), sort_keys=True, default=str)


def language() -> str | None:
    return get_config().get_section("web_ui").get("language")


def scrub(text: str) -> str:
    # The route names the resolved path, which differs from the temp path on macOS.
    for path in (CONFIG_FILE.resolve(), CONFIG_FILE):
        text = text.replace(str(path), "<config>")
    return text


def post(
    client: Any,
    route: str,
    content_type: str | None,
    body: bytes,
    headers: dict[str, str] | None = None,
) -> dict[str, Any]:
    kwargs: dict[str, Any] = {"data": body, "environ_overrides": LOOPBACK}
    if content_type is not None:
        kwargs["content_type"] = content_type
    if headers:
        kwargs["headers"] = headers
    before = settings()
    # The editor is a stub: the open route would start a program on this machine.
    with (
        mock.patch("ai_intervention_agent.web_ui_routes.system.subprocess.Popen"),
        mock.patch(
            "ai_intervention_agent.web_ui_routes.system._detect_default_editor",
            return_value=("/usr/local/bin/cursor", []),
        ),
    ):
        resp = client.post(route, **kwargs)
    return {
        "status": resp.status_code,
        "type": resp.mimetype,
        "text": scrub(resp.get_data(as_text=True)),
        "changed": settings() != before,
    }


def record_calls(client: Any) -> list[dict[str, Any]]:
    calls = []
    for route in [*STRICT_ROUTES, *LENIENT_ROUTES]:
        for name, content_type, body in SHAPES:
            out = post(client, route, content_type, body_bytes(body))
            calls.append({"in": {"route": route, "shape": name}, "out": out})
    return calls


def object_body(value: Any) -> bytes:
    return json.dumps(value).encode()


# (label, how the body and the headers are made)
SEQUENCE: list[tuple[str, dict[str, Any]]] = [
    ("object without language is auto", {"body": {}}),
    ("language outside the list", {"body": {"language": "fr"}}),
    ("null leaves the language alone", {"raw": b"null"}),
    ("a list leaves the language alone", {"raw": b"[1]"}),
    ("over-nested body", {"raw": ["[", NESTING, "]", NESTING]}),
    ("the next request is served", {"body": {"language": "en"}}),
    ("a refused body in Chinese", {"raw": b"[1]", "language": "zh-CN"}),
    ("a refused body in Traditional Chinese", {"raw": b"null", "language": "zh-TW"}),
    ("a refused body after a choice", {"raw": b"hello", "type": "text/plain"}),
    ("the language comes back", {"body": {"language": "zh-TW"}}),
    ("the language is auto again", {"body": {"language": "auto"}}),
]


def record_sequence(client: Any) -> list[dict[str, Any]]:
    out = []
    for label, step in SEQUENCE:
        raw = step.get("raw")
        if raw is None:
            raw = object_body(step["body"])
        content_type = step.get("type", "application/json")
        headers = {"Accept-Language": step["language"]} if "language" in step else None
        answer = post(
            client, "/api/update-language", content_type, body_bytes(raw), headers
        )
        answer["language"] = language()
        out.append(
            {
                "in": {
                    "label": label,
                    **body_json(raw),
                    "content_type": content_type,
                    "accept_language": step.get("language"),
                },
                "out": answer,
            }
        )
    return out


# A body that is an object keeps its meaning on the four routes that read an object.
OBJECTS: list[tuple[str, dict[str, Any]]] = [
    ("/api/update-notification-config", {}),
    ("/api/update-feedback-config", {}),
    ("/api/notify-new-tasks", {}),
    ("/api/test-bark", {}),
    ("/api/test-bark", {"bark_device_key": ""}),
    ("/api/system/log-level", {}),
    ("/api/system/notifications/test", {}),
    ("/api/system/notifications/test", {"provider": "bark"}),
    ("/api/system/notifications/test", {"provider": "nope"}),
    (f"/api/tasks/{TASK_ID}/extend", {}),
    (f"/api/tasks/{TASK_ID}/extend", {"seconds": 60}),
]


def record_objects(client: Any) -> list[dict[str, Any]]:
    out = []
    for route, body in OBJECTS:
        answer = post(client, route, "application/json", object_body(body))
        out.append({"in": {"route": route, "body": body}, "out": answer})
    return out


def main() -> None:
    client = make_client()
    data = {
        "shapes": [shape_json(shape) for shape in SHAPES],
        "calls": record_calls(client),
        "sequence": record_sequence(client),
        "objects": record_objects(client),
    }
    write_vectors("routes_body_shapes", data)


if __name__ == "__main__":
    main()
