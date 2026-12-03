"""Temp trees for the recorders of the local images slice.

A tree is a dict that goes into the vector file, so that the Rust test builds the same files:

- `dirs`: folders, as paths below the root.
- `files`: path to bytes. The bytes are a list of parts, as in `_uploads_blob.py`.
- `links`: path of a symbolic link to its target. `<root>` in a target stands for the root.
- `fifos`: named pipes.
- `locked`: files that get mode 000. A reader that is not the superuser cannot open them.

The root is the real path of a fresh folder in `/tmp`, so that it is short and a result can be
told from the root by its text alone. `<root>` stands for it in a prompt, a setting and a result.
A placeholder shows at most 120 characters of a destination, so a long root would change what a
case gives. A recorder runs each case under two roots of different lengths and requires the same
result under both. The Rust test runs under a root of its own in `/tmp`.
"""

from __future__ import annotations

import base64
import contextlib
import os
import shutil
import tempfile
from collections.abc import Generator
from pathlib import Path
from typing import Any

ROOT = "<root>"


def decode_parts(parts: list[Any]) -> bytes:
    out = bytearray()
    for part in parts:
        if isinstance(part, str):
            out += base64.b64decode(part)
        else:
            assert part[0] == "fill"
            out += bytes([part[1]]) * part[2]
    return bytes(out)


def build(root: Path, spec: dict[str, Any]) -> None:
    for rel in spec.get("dirs", []):
        (root / rel).mkdir(parents=True, exist_ok=True)
    for rel, parts in spec.get("files", {}).items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(decode_parts(parts))
    for rel, target in spec.get("links", {}).items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        os.symlink(target.replace(ROOT, str(root)), path)
    for rel in spec.get("fifos", []):
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        os.mkfifo(path)
    for rel in spec.get("locked", []):
        (root / rel).chmod(0)


@contextlib.contextmanager
def tree(spec: dict[str, Any], *, extra_depth: int = 0) -> Generator[Path]:
    """Build `spec` under a fresh root, and remove it afterwards.

    `extra_depth` adds a folder of that many characters to the root, which makes it longer.
    """
    base = Path(os.path.realpath(tempfile.mkdtemp(prefix="li-", dir="/tmp")))
    root = base / ("r" * extra_depth) if extra_depth else base
    root.mkdir(parents=True, exist_ok=True)
    try:
        build(root, spec)
        yield root
    finally:
        for path in root.rglob("*"):
            if path.is_symlink():
                continue
            with contextlib.suppress(OSError):
                path.chmod(0o755 if path.is_dir() else 0o644)
        shutil.rmtree(base, ignore_errors=True)


def fill(text: str, root: Path) -> str:
    """The text of a case with `<root>` replaced by the root."""
    return text.replace(ROOT, str(root))


def blur(text: str, root: Path) -> str:
    """The text of a result with the root replaced by `<root>`."""
    return text.replace(str(root), ROOT)
