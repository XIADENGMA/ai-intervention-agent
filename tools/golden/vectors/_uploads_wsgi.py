"""Builders for the upload vectors that send a request through Flask: a WSGI environ made by hand,
and bodies written as pieces.

The environ is built the way the development server of Werkzeug builds it. A request with a
`Content-Length` has no `wsgi.input_terminated`, and a chunked request has it. The test client of
Werkzeug sets it for both, so it is not used.

A piece is bytes, or `(byte, count)` for a byte that repeats, so that a large body costs a few
bytes in a vector file.
"""

from __future__ import annotations

import hashlib
import io
from collections.abc import Sequence
from typing import Any

from _uploads_blob import Blob

Piece = bytes | tuple[int, int]

CRLF = b"\r\n"
LF = b"\n"
CR = b"\r"


class Resetting(io.RawIOBase):
    """A body that a reset ends after `after` bytes.

    A read that would pass that point fails and gives nothing, as `BufferedReader` over a socket
    does: the bytes it had read for that call are lost.
    """

    def __init__(self, body: bytes, after: int) -> None:
        self.data = body[:after]
        self.at = 0

    def readable(self) -> bool:
        return True

    def readinto(self, buffer: Any) -> int:
        size = len(buffer)
        if self.at + size > len(self.data):
            raise OSError("connection reset")
        buffer[:size] = self.data[self.at : self.at + size]
        self.at += size
        return size


def environ(
    content_type: str | None,
    body: bytes,
    chunked: bool,
    length: int | None,
    resets_after: int | None,
) -> dict[str, Any]:
    env: dict[str, Any] = {
        "REQUEST_METHOD": "POST",
        "SCRIPT_NAME": "",
        "PATH_INFO": "/api/submit",
        "QUERY_STRING": "",
        "SERVER_NAME": "127.0.0.1",
        "SERVER_PORT": "8080",
        "SERVER_PROTOCOL": "HTTP/1.1",
        "HTTP_HOST": "127.0.0.1:8080",
        "wsgi.version": (1, 0),
        "wsgi.url_scheme": "http",
        "wsgi.input": (
            io.BufferedReader(io.BytesIO(body))
            if resets_after is None
            else Resetting(body, resets_after)
        ),
        "wsgi.errors": io.StringIO(),
        "wsgi.multithread": True,
        "wsgi.multiprocess": False,
        "wsgi.run_once": False,
    }
    if content_type is not None:
        env["CONTENT_TYPE"] = content_type
    if chunked:
        env["HTTP_TRANSFER_ENCODING"] = "chunked"
        env["wsgi.input_terminated"] = True
    elif length is not None:
        env["CONTENT_LENGTH"] = str(length)
    return env


def merge(pieces: Sequence[Piece]) -> list[Piece]:
    out: list[Piece] = []
    for piece in pieces:
        if isinstance(piece, tuple):
            if piece[1]:
                out.append(piece)
        elif piece:
            if out and isinstance(out[-1], bytes):
                out[-1] += piece
            else:
                out.append(piece)
    return out


def part(
    name: str | None,
    value: Piece | list[Piece] = b"",
    *,
    filename: str | None = None,
    content_type: str | None = None,
    extra: bytes | list[Piece] = b"",
    disposition: str | None = None,
    nl: bytes = CRLF,
) -> list[Piece]:
    if disposition is None:
        disposition = "form-data"
        if name is not None:
            disposition += f'; name="{name}"'
        if filename is not None:
            disposition += f'; filename="{filename}"'
    head = b"Content-Disposition: " + disposition.encode() + nl
    if content_type is not None:
        head += b"Content-Type: " + content_type.encode() + nl
    values = value if isinstance(value, list) else [value]
    extras = extra if isinstance(extra, list) else [extra]
    return [head, *extras, nl, *values]


def assemble(
    parts: list[list[Piece]],
    boundary: str = "b",
    *,
    nl: bytes = CRLF,
    preamble: bytes | list[Piece] = b"",
    epilogue: bytes | list[Piece] = b"",
    lead: bool = True,
    close: bool = True,
    final_nl: bool = True,
) -> list[Piece]:
    mark = b"--" + boundary.encode()
    pieces: list[Piece] = [*(preamble if isinstance(preamble, list) else [preamble])]
    for index, body in enumerate(parts):
        pieces.append((nl if index > 0 or lead else b"") + mark + nl)
        pieces += body
    if close:
        pieces.append(nl + mark + b"--" + (nl if final_nl else b""))
    pieces += epilogue if isinstance(epilogue, list) else [epilogue]
    return pieces


def multipart(boundary: str = "b") -> str:
    return f"multipart/form-data; boundary={boundary}"


URLENCODED = "application/x-www-form-urlencoded"


def body_length(pieces: Sequence[Piece]) -> int:
    return len(Blob(*merge(pieces)).data())


def compact(value: str) -> Any:
    """A text value as it is, or its length and SHA-256 when it is long."""
    if len(value) <= 1000:
        return value
    return ["long", len(value), hashlib.sha256(value.encode("utf-8")).hexdigest()]
