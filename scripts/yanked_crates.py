#!/usr/bin/env python3
"""Fail when a crates.io package in Cargo.lock is yanked or cannot be read.

`cargo audit` asks the crates.io index for every crate at once and gives each
request 10 seconds. On this machine that burst leaves timeout lines in the log
and still exits 0, so a crate that was not read does not fail the command.

This check reads the same registry replacement that cargo uses, asks for at
most 8 crates at a time, and fails when a request fails, a locked version is
missing, or that version is yanked. `make dependency-audit` runs it after
`cargo audit --no-yanked`. The release workflow still runs the full
`cargo-audit audit`.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import tomllib
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATES_IO_SOURCE = "registry+https://github.com/rust-lang/crates.io-index"
DEFAULT_INDEX = "https://index.crates.io"
WORKERS = 8
TIMEOUT_SECONDS = 10
USER_AGENT = "ai-intervention-agent-yanked-crates"


def index_path(name: str) -> str:
    lowered = name.lower()
    if len(lowered) == 1:
        return f"1/{lowered}"
    if len(lowered) == 2:
        return f"2/{lowered}"
    if len(lowered) == 3:
        return f"3/{lowered[0]}/{lowered}"
    return f"{lowered[:2]}/{lowered[2:4]}/{lowered}"


def _config_paths(start: Path) -> list[Path]:
    paths: list[Path] = []
    home = Path(os.environ.get("CARGO_HOME") or (Path.home() / ".cargo"))
    for name in ("config", "config.toml"):
        candidate = home / name
        if candidate.is_file():
            paths.append(candidate)
    directories: list[Path] = []
    current = start.resolve()
    while True:
        directories.append(current)
        if current.parent == current:
            break
        current = current.parent
    for directory in reversed(directories):
        for name in ("config", "config.toml"):
            candidate = directory / ".cargo" / name
            if candidate.is_file() and candidate not in paths:
                paths.append(candidate)
    return paths


def _merged_sources(start: Path) -> dict[str, dict[str, object]]:
    sources: dict[str, dict[str, object]] = {}
    for path in _config_paths(start):
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        source = data.get("source")
        if not isinstance(source, dict):
            continue
        for name, table in source.items():
            if not isinstance(name, str) or not isinstance(table, dict):
                continue
            merged = sources.setdefault(name, {})
            merged.update(table)
    return sources


def index_base(start: Path) -> str:
    sources = _merged_sources(start)
    crates_io = sources.get("crates-io")
    if crates_io is None:
        return DEFAULT_INDEX
    replacement = crates_io.get("replace-with")
    if replacement is None:
        return DEFAULT_INDEX
    if not isinstance(replacement, str) or not replacement:
        raise ValueError("crates.io replacement name is empty")
    replaced = sources.get(replacement)
    if replaced is None:
        raise ValueError(f"crates.io replacement {replacement} has no source table")
    registry = replaced.get("registry")
    if not isinstance(registry, str) or not registry:
        raise ValueError(f"crates.io replacement {replacement} has no registry URL")
    if not registry.startswith("sparse+"):
        raise ValueError(f"crates.io replacement is not a sparse index: {registry}")
    url = registry[len("sparse+") :].rstrip("/")
    if not url.startswith("https://") and not url.startswith("http://"):
        raise ValueError(f"crates.io replacement is not an HTTP index: {registry}")
    return url


def locked_crates(lock_text: str) -> list[tuple[str, str]]:
    packages: list[tuple[str, str]] = []
    name = version = source = None
    for line in [*lock_text.splitlines(), "[[package]]"]:
        if line.startswith("name = "):
            name = line.split("=", 1)[1].strip().strip('"')
        elif line.startswith("version = "):
            version = line.split("=", 1)[1].strip().strip('"')
        elif line.startswith("source = "):
            source = line.split("=", 1)[1].strip().strip('"')
        elif line.startswith("[[package]]"):
            if name and version and source == CRATES_IO_SOURCE:
                packages.append((name, version))
            name = version = source = None
    return packages


def _fetch(url: str) -> str:
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(request, timeout=TIMEOUT_SECONDS) as response:
        return response.read().decode("utf-8")


def read_crate(base: str, name: str) -> str:
    url = f"{base}/{index_path(name)}"
    try:
        return _fetch(url)
    except (urllib.error.URLError, TimeoutError, OSError):
        return _fetch(url)


def version_state(body: str, version: str) -> str:
    for line in body.splitlines():
        if not line.strip():
            continue
        row = json.loads(line)
        if row.get("vers") == version:
            return "yanked" if row.get("yanked") else "present"
    return "missing"


def check(lock_path: Path, start: Path) -> tuple[int, list[str]]:
    packages = locked_crates(lock_path.read_text(encoding="utf-8"))
    if not packages:
        return 1, ["yanked-crates: FAIL: Cargo.lock has no crates.io packages"]
    base = index_base(start)
    names = sorted({name for name, _version in packages})
    bodies: dict[str, str] = {}
    failures: list[str] = []

    def load(name: str) -> tuple[str, str | None, str | None]:
        try:
            return name, read_crate(base, name), None
        except (urllib.error.URLError, TimeoutError, OSError, UnicodeError) as exc:
            return name, None, f"{type(exc).__name__}: {exc}"

    with ThreadPoolExecutor(max_workers=WORKERS) as pool:
        for name, body, problem in pool.map(load, names):
            if problem is not None or body is None:
                failures.append(f"yanked-crates: FAIL: {name}: {problem}")
            else:
                bodies[name] = body

    yanked = 0
    for name, version in packages:
        body = bodies.get(name)
        if body is None:
            continue
        state = version_state(body, version)
        if state == "missing":
            failures.append(
                f"yanked-crates: FAIL: {name} {version} is not in the index"
            )
        elif state == "yanked":
            yanked += 1
            failures.append(f"yanked-crates: FAIL: {name} {version} is yanked")

    if failures:
        return 1, failures
    return 0, [
        f"yanked-crates: PASS: {len(packages)} crates.io packages, {yanked} yanked"
    ]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", type=Path, default=ROOT / "Cargo.lock")
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    try:
        code, lines = check(args.lock, args.root)
    except (OSError, ValueError, tomllib.TOMLDecodeError) as exc:
        print(f"yanked-crates: FAIL: {exc}")
        return 1
    for line in lines:
        print(line)
    return code


if __name__ == "__main__":
    sys.exit(main())
