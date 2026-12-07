"""Every tracked path outside `tests/` has a row in `docs/rust-rewrite/cutover/files.tsv`, and no row is dead, shadowed or malformed.

`python tools/cutover/run.py files-check` decides that, and it exits 1 when it finds a loose end. The full verification of the rewrite ran it
as the second of three commands joined by `;` (stage Q14), and the exit code that the script records is the one of the last command, so a
failure of `files-check` never showed in the summary. It showed in the logs: four `unmatched: packaging/pypi/...` lines (the files of the
PyPI wheel, added on 2026-12-05) sat in the Q14 logs of ten rounds, from round 8 to round 28, until the review of round 28 read one of them.
This test runs the tool in a subprocess, with the interpreter of pytest, so that the check fails in every run of the suite (a hook, CI and
the full verification), and it puts the output of the tool into the message of the failure.

The tool reads the list of tracked files from `git ls-files`, so a file that was never added is not looked at, and a file that was staged
is. The test needs a work tree of git and the `git` program, and it skips without them (a source archive has neither).
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
TOOL = ROOT / "tools" / "cutover" / "run.py"
INVENTORY = ROOT / "docs" / "rust-rewrite" / "cutover" / "files.tsv"


def _work_tree_with_the_inventory() -> None:
    git = shutil.which("git")
    if git is None:
        pytest.skip("git is not installed")
    inside = subprocess.run(
        [git, "-C", str(ROOT), "rev-parse", "--is-inside-work-tree"],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    if inside.returncode != 0 or inside.stdout.strip() != "true":
        pytest.skip("not a work tree of git")
    if not TOOL.is_file() or not INVENTORY.is_file():
        pytest.skip("the cutover tools and their inventory are not in this tree")


def test_files_check_finds_no_loose_end() -> None:
    _work_tree_with_the_inventory()
    done = subprocess.run(
        [sys.executable, str(TOOL), "files-check"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    assert done.returncode == 0, done.stdout + done.stderr
    # The exit code is the check. The lines are what a reader sees when it fails, and none may be there when it passes.
    loose = [
        line
        for line in done.stdout.splitlines()
        if line.startswith(("unmatched:", "dead pattern", "shadowed pattern"))
    ]
    assert loose == []
