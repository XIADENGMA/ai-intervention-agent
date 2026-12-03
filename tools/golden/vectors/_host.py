"""Shared by the system-host recorders: temp trees, `<root>` in text, scoped environment.

A scenario describes a tree of directories, files with modes, links and locked directories. The
recorder builds it in a fresh directory, runs the Python baseline there, and writes the results
with the path of that directory replaced by `<root>`. The Rust replay builds the same tree in a
directory of its own and puts its path where `<root>` stands.

Import this module after `isolate_config()`.
"""

from __future__ import annotations

import contextlib
import os
import shutil
import tempfile
from collections.abc import Generator, Iterable
from pathlib import Path
from typing import Any

ROOT = "<root>"


def fill(text: str, root: Path) -> str:
    """`text` with `<root>` replaced by the real directory."""
    return text.replace(ROOT, str(root))


def blur(value: Any, root: Path) -> Any:
    """`value` with the real directory written as `<root>` in every string that it holds."""
    if isinstance(value, str):
        return value.replace(str(root), ROOT)
    if isinstance(value, list):
        return [blur(item, root) for item in value]
    if isinstance(value, dict):
        return {blur(key, root): blur(item, root) for key, item in value.items()}
    return value


def build_tree(root: Path, tree: dict[str, Any]) -> None:
    """Directories first, then files (`{path: [content, octal mode]}`), then links, then locks."""
    for rel in tree.get("dirs", []):
        (root / rel).mkdir(parents=True, exist_ok=True)
    for rel, (content, mode) in tree.get("files", {}).items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
        path.chmod(int(mode, 8))
    for rel, target in tree.get("links", {}).items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.symlink_to(fill(target, root))
    for rel in tree.get("locked", []):
        (root / rel).chmod(0)


@contextlib.contextmanager
def built_tree(tree: dict[str, Any]) -> Generator[Path]:
    """A fresh directory with the tree in it. Its own path holds no link: macOS puts `/tmp` behind one."""
    root = Path(os.path.realpath(tempfile.mkdtemp(prefix="aiia-host-")))
    try:
        build_tree(root, tree)
        yield root
    finally:
        for rel in tree.get("locked", []):
            with contextlib.suppress(OSError):
                (root / rel).chmod(0o700)
        shutil.rmtree(root, ignore_errors=True)


@contextlib.contextmanager
def scoped_env(values: dict[str, str], managed: Iterable[str]) -> Generator[None]:
    """Clear the `managed` variables, set `values`, and put everything back afterwards."""
    names = [*managed, *values]
    saved = {name: os.environ.get(name) for name in names}
    for name in names:
        os.environ.pop(name, None)
    os.environ.update(values)
    try:
        yield
    finally:
        for name in names:
            os.environ.pop(name, None)
        for name, value in saved.items():
            if value is not None:
                os.environ[name] = value


@contextlib.contextmanager
def in_directory(path: Path) -> Generator[None]:
    """Work in `path`, and come back."""
    before = os.getcwd()
    os.chdir(path)
    try:
        yield
    finally:
        os.chdir(before)
