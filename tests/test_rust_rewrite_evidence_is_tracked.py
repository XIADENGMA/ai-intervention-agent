"""Nothing under `docs/rust-rewrite/` may be hidden from git by `.gitignore`.

`.gitignore` skips `*.log` and `logs/`. The evidence of the Rust rewrite is made of logs, so a commit made with
`git add -A` leaves them on the disk of the author and out of the tree of every reader (round 10b did that to 467 of
its logs, and the review of round 11 found it). A file that is on disk and ignored under `docs/rust-rewrite/` is
always that mistake: a log has to be added with `git add -f`.

The test needs a work tree of git and the `git` program, and it skips without them (a source archive has neither).
It lists only files that `.gitignore` hides. A file that is new and not ignored shows in `git status` and does not
belong here.
"""

from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = "docs/rust-rewrite"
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


def test_no_file_of_the_rust_rewrite_records_is_hidden_by_gitignore() -> None:
    inside = _git("rev-parse", "--is-inside-work-tree")
    if inside.returncode != 0 or inside.stdout.strip() != "true":
        pytest.skip("this is not a work tree of git")
    if not (ROOT / EVIDENCE).is_dir():
        pytest.skip(f"{EVIDENCE} is not here")
    listed = _git(
        "ls-files", "--others", "--ignored", "--exclude-standard", "--", EVIDENCE
    )
    assert listed.returncode == 0, listed.stderr
    hidden = [name for name in listed.stdout.splitlines() if not _is_litter(name)]
    assert hidden == [], (
        f"{len(hidden)} file(s) under {EVIDENCE}/ are on the disk and ignored by .gitignore, so no commit has them. "
        f"Add them with `git add -f`. The first: {hidden[:5]}"
    )
