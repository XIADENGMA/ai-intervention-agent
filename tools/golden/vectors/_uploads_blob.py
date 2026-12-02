"""Bytes for the upload vectors, kept as parts so that a large body costs a few bytes in a file.

A part is a string, which is base64 of bytes, or `["fill", byte, count]`, which repeats one byte.
`crates/ai-intervention-agent/tests/uploads_support/mod.rs` reads the same form.
"""

from __future__ import annotations

import base64
from typing import Any

Part = str | list[Any]


def b64(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii")


class Blob:
    """Bytes kept as parts for the vector file, joined for the call."""

    def __init__(self, *parts: bytes | tuple[int, int]) -> None:
        self.parts = parts

    def data(self) -> bytes:
        out = bytearray()
        for part in self.parts:
            if isinstance(part, tuple):
                byte, count = part
                out += bytes([byte]) * count
            else:
                out += part
        return bytes(out)

    def spec(self) -> list[Part]:
        out: list[Part] = []
        for part in self.parts:
            if isinstance(part, tuple):
                if part[1]:
                    out.append(["fill", part[0], part[1]])
            elif part:
                out.append(b64(part))
        return out
