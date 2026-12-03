"""Request steps for the write-route recorders.

A request step is a dict that both the recorder and the Rust replay turn into one HTTP request.
The body is a list of chunks, so a recorder can describe a 10 MB prompt without storing it:

    "text"                      UTF-8 text
    {"b64": "..."}              bytes
    {"repeat": ["x", 1000]}     the UTF-8 bytes of the unit, repeated

The headers carry the content type. `length` replaces the `Content-Length` that the client would
send, which shows what the app does with a body that claims to be too large. Nothing here reads a
clock or a random source, so the same call builds the same step.
"""

from __future__ import annotations

import base64
import json
from typing import Any
from urllib.parse import urlencode

BOUNDARY = "----aiiaWriteBoundary7MA4YWxkTrZu0gW"
JSON_TYPE = "application/json"
FORM_TYPE = "application/x-www-form-urlencoded"
MULTIPART_TYPE = f"multipart/form-data; boundary={BOUNDARY}"


def j(value: Any) -> str:
    """Compact JSON text with ASCII escapes, so a lone surrogate or a control character survives."""
    return json.dumps(value, ensure_ascii=True, separators=(",", ":"))


def b64(data: bytes) -> dict[str, str]:
    return {"b64": base64.b64encode(data).decode("ascii")}


def repeat(unit: str, count: int) -> dict[str, list[Any]]:
    return {"repeat": [unit, count]}


def chunks_of(body: Any) -> list[Any]:
    if body is None:
        return []
    if isinstance(body, bytes):
        return [b64(body)]
    if isinstance(body, str | dict):
        return [body]
    return list(body)


def request(
    request_id: str,
    path: str,
    *,
    method: str = "POST",
    body: Any = None,
    content_type: str | None = None,
    headers: dict[str, str] | None = None,
    length: int | None = None,
    watch: list[str] | None = None,
) -> dict[str, Any]:
    step: dict[str, Any] = {
        "op": "request",
        "id": request_id,
        "method": method,
        "path": path,
    }
    merged = dict(headers or {})
    if content_type is not None:
        merged["Content-Type"] = content_type
    if merged:
        step["headers"] = merged
    chunks = chunks_of(body)
    if chunks:
        step["body"] = chunks
    if length is not None:
        step["length"] = length
    if watch is not None:
        step["watch"] = watch
    return step


def json_request(
    request_id: str, path: str, value: Any, **fields: Any
) -> dict[str, Any]:
    fields.setdefault("content_type", JSON_TYPE)
    return request(request_id, path, body=j(value), **fields)


def form_request(
    request_id: str, path: str, pairs: list[tuple[str, str]], **fields: Any
) -> dict[str, Any]:
    return request(
        request_id, path, body=urlencode(pairs), content_type=FORM_TYPE, **fields
    )


def multipart_request(
    request_id: str,
    path: str,
    *,
    fields: list[tuple[str, str]] | None = None,
    files: list[dict[str, Any]] | None = None,
    **extra: Any,
) -> dict[str, Any]:
    """A multipart form. A file is `name`, `filename` (None for a part with no file name),
    `content_type` (None for none), and `data` bytes or `("repeat", unit, count)` for a big file.
    A file with `nameless` set has no `name` in its disposition."""
    out: list[Any] = []
    for name, value in fields or []:
        out.append(
            f'--{BOUNDARY}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n'
        )
        out.append(b64(value.encode("utf-8")))
        out.append("\r\n")
    for item in files or []:
        disposition = "form-data"
        if not item.get("nameless"):
            disposition += f'; name="{item["name"]}"'
        if item.get("filename") is not None:
            disposition += f'; filename="{item["filename"]}"'
        head = f"--{BOUNDARY}\r\nContent-Disposition: {disposition}\r\n"
        if item.get("content_type") is not None:
            head += f"Content-Type: {item['content_type']}\r\n"
        out.append(head + "\r\n")
        data = item["data"]
        if isinstance(data, tuple):
            _, unit, count = data
            out.append(repeat(unit, count))
        else:
            out.append(b64(data))
        out.append("\r\n")
    out.append(f"--{BOUNDARY}--\r\n")
    return request(request_id, path, body=out, content_type=MULTIPART_TYPE, **extra)


def file(
    name: str,
    data: Any,
    *,
    filename: str | None = "a.png",
    content_type: str | None = "image/png",
    nameless: bool = False,
) -> dict[str, Any]:
    return {
        "name": name,
        "data": data,
        "filename": filename,
        "content_type": content_type,
        "nameless": nameless,
    }


def render_body(chunks: list[Any]) -> bytes:
    """The bytes of a body. The Rust replay builds the same bytes from the same chunks."""
    out = bytearray()
    for chunk in chunks:
        if isinstance(chunk, str):
            out += chunk.encode("utf-8")
        elif "b64" in chunk:
            out += base64.b64decode(chunk["b64"])
        else:
            unit, count = chunk["repeat"]
            out += unit.encode("utf-8") * count
    return bytes(out)
