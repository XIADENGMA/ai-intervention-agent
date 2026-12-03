"""Steps that the recorders of the submit routes share.

The tests of the submit routes name two routes: `POST /api/tasks/<id>/submit` (the task route)
and `POST /api/submit` (the legacy route). A step here is a step of `_tasks_write_steps` with the
path and the language filled in, so a table of bodies can be sent to both routes.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _tasks_write_steps import (
    FORM_TYPE,
    JSON_TYPE,
    MULTIPART_TYPE,
    file,
    form_request,
    j,
    multipart_request,
    request,
)

EN = {"Accept-Language": "en"}
PNG = b"\x89PNG\r\n\x1a\n" + bytes(64)
LEGACY = "/api/submit"

__all__ = [
    "EN",
    "FORM_TYPE",
    "JSON_TYPE",
    "LEGACY",
    "MULTIPART_TYPE",
    "PNG",
    "add",
    "answer_form",
    "complete",
    "json_body",
    "legacy_post",
    "picture",
    "pictures",
    "send",
    "task_post",
    "task_url",
]


def add(task_id: str, prompt: str = "p", **fields: Any) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, "timeout": 0, **fields}


def complete(task_id: str, result: dict[str, Any]) -> dict[str, Any]:
    return {"op": "complete", "task_id": task_id, "result": result}


def task_url(task_id: str) -> str:
    return f"/api/tasks/{task_id}/submit"


def send(
    request_id: str, path: str, spec: dict[str, Any], *, language: str | None = "en"
) -> dict[str, Any]:
    """A request from a spec: `body`, `content_type`, `query` and `length`, all optional."""
    headers = {"Accept-Language": language} if language else None
    fields = {key: value for key, value in spec.items() if key != "query"}
    return request(request_id, path + spec.get("query", ""), headers=headers, **fields)


def task_post(
    request_id: str, task_id: str, spec: dict[str, Any], **extra: Any
) -> dict[str, Any]:
    return send(request_id, task_url(task_id), spec, **extra)


def legacy_post(request_id: str, spec: dict[str, Any], **extra: Any) -> dict[str, Any]:
    return send(request_id, LEGACY, spec, **extra)


def answer_form(
    fields: list[tuple[str, str]], *, multipart: bool = False
) -> dict[str, Any]:
    """The spec of a form with these fields, urlencoded or multipart."""
    if multipart:
        step = multipart_request("x", "/", fields=fields)
        return {"body": step["body"], "content_type": MULTIPART_TYPE}
    step = form_request("x", "/", fields)
    return {"body": step["body"], "content_type": FORM_TYPE}


def picture(
    name: str, *, fields: list[tuple[str, str]] | None = None
) -> dict[str, Any]:
    """The spec of a multipart form with a small PNG in the field `name`."""
    return pictures([name], fields=fields)


def pictures(
    names: list[str], *, fields: list[tuple[str, str]] | None = None
) -> dict[str, Any]:
    step = multipart_request(
        "x",
        "/",
        fields=fields or [],
        files=[file(name, PNG, filename="shot.png") for name in names],
    )
    return {"body": step["body"], "content_type": MULTIPART_TYPE}


def json_body(value: Any) -> dict[str, Any]:
    return {"body": j(value), "content_type": JSON_TYPE}
