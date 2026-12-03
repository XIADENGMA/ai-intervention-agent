"""Count the test cases of each file with `pytest --collect-only`.

This is the only place that starts pytest. It never runs a test. The collection imports every
test module, so it needs the oracle Python and `PYTHONPATH=src`.
"""

from __future__ import annotations

import os
import subprocess
from collections import defaultdict
from pathlib import Path


def run_collect(repo: Path, python: str) -> str:
    """The `-q` listing of every case under `tests/`, one `file::name` per line."""
    env = dict(os.environ, PYTHONPATH="src", PYTHONDONTWRITEBYTECODE="1")
    done = subprocess.run(
        [
            python,
            "-m",
            "pytest",
            "--collect-only",
            "-q",
            "-p",
            "no:cacheprovider",
            "tests",
        ],
        cwd=repo,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if done.returncode != 0:
        raise RuntimeError(
            f"pytest --collect-only failed ({done.returncode}):\n{done.stderr[-2000:]}"
        )
    return done.stdout


def parse_listing(listing: str) -> dict[str, list[str]]:
    """Case names per file. A file that pytest does not list is absent."""
    cases: dict[str, list[str]] = defaultdict(list)
    for line in listing.splitlines():
        file, sep, name = line.partition("::")
        if sep and file.startswith("tests/"):
            cases[file].append(name)
    return dict(cases)
