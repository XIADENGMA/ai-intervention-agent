"""Nothing under `docs/rust-rewrite/` may be missing from git, and every path that the records name must exist in it.

`.gitignore` skips `*.log` and `logs/`. The evidence of the Rust rewrite is made of logs, so a commit made with
`git add -A` leaves them on the disk of the author and out of the tree of every reader (round 10b did that to 467 of
its logs, and the review of round 11 found it). Two more ways to leave a record out came up in round 12: a file that
is new and not ignored, which `git status` shows and a hurried commit can skip, and a path that a text names and
that exists nowhere, neither on the disk nor in a commit. The three tests below look at each:

- No file under `docs/rust-rewrite/` is ignored by `.gitignore`. A log has to be added with `git add -f`.
- No file under `docs/rust-rewrite/` is untracked. A new record is added (`git add`) before the tests run.
- `tracked-check.py` (kept as `docs/rust-rewrite/evidence/final/scripts/tracked-check.py.txt`) reads the audit and the
  README of the Firefox round and exits 1 when a path that they name exists on the disk and is not tracked, or looks
  like a file and matches no tracked path and is not on its list of names that are no files.

The tests need a work tree of git and the `git` program, and they skip without them (a source archive has neither).
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = "docs/rust-rewrite"
CHECK = ROOT / EVIDENCE / "evidence/final/scripts/tracked-check.py.txt"
# What a file browser or an interpreter leaves behind. These are ignored on purpose and are not records.
LITTER_NAMES = {".DS_Store", "Thumbs.db", "desktop.ini"}


def _is_litter(name: str) -> bool:
    path = Path(name)
    return (
        path.name in LITTER_NAMES
        or path.suffix == ".pyc"
        or "__pycache__" in path.parts
    )


def _git(*args: str) -> subprocess.CompletedProcess[str]:
    git = shutil.which("git")
    if git is None:
        pytest.skip("git is not installed")
    return subprocess.run(
        [git, "-C", str(ROOT), *args],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


def _work_tree_with_records() -> None:
    inside = _git("rev-parse", "--is-inside-work-tree")
    if inside.returncode != 0 or inside.stdout.strip() != "true":
        pytest.skip("this is not a work tree of git")
    if not (ROOT / EVIDENCE).is_dir():
        pytest.skip(f"{EVIDENCE} is not here")


def test_no_file_of_the_rust_rewrite_records_is_hidden_by_gitignore() -> None:
    _work_tree_with_records()
    listed = _git(
        "ls-files", "--others", "--ignored", "--exclude-standard", "--", EVIDENCE
    )
    assert listed.returncode == 0, listed.stderr
    hidden = [name for name in listed.stdout.splitlines() if not _is_litter(name)]
    assert hidden == [], (
        f"{len(hidden)} file(s) under {EVIDENCE}/ are on the disk and ignored by .gitignore, so no commit has them. "
        f"Add them with `git add -f`. The first: {hidden[:5]}"
    )


def test_no_file_of_the_rust_rewrite_records_is_untracked() -> None:
    _work_tree_with_records()
    listed = _git("ls-files", "--others", "--exclude-standard", "--", EVIDENCE)
    assert listed.returncode == 0, listed.stderr
    untracked = [name for name in listed.stdout.splitlines() if not _is_litter(name)]
    assert untracked == [], (
        f"{len(untracked)} file(s) under {EVIDENCE}/ are on the disk and in no commit and not in the index. "
        f"Add them with `git add`. The first: {untracked[:5]}"
    )


def test_every_path_that_the_records_name_is_tracked_or_listed() -> None:
    _work_tree_with_records()
    if not CHECK.is_file():
        pytest.skip("the check script of the records is not here")
    done = subprocess.run(
        [sys.executable, str(CHECK), str(ROOT)],
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    assert done.returncode == 0, done.stdout[-3000:] + done.stderr[-1000:]
