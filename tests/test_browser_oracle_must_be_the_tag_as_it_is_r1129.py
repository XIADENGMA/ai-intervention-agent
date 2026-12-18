"""The oracle of the browser scripts must be the tag as it is: a changed file in its worktree stops the start.

On 2026-12-18 a worktree of the tag held the new `offline.html`, which a vector had been recorded with. The old
product answered 404 for the animation that the new page asks for, so J-01 of `s12_pages.mjs` failed in
Chromium and WebKit (18 of 270 checks). In the same run H-03 of `s8_notify.mjs` passed, and it should not have:
the proxy sent the offline page of the oracle to the worker, so the check set the new page against itself. With
a clean worktree the same check failed three times in each engine, and that showed that the proxy had the gap.

`assertOracleUnchanged` of `tools/ui-dev/lib.mjs` makes the first case loud. `startOracle` calls it before it
starts the process. These tests run it with Node on throwaway git repositories, so they need no oracle.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "tools" / "ui-dev" / "lib.mjs"
UI_DEV_README = ROOT / "tools" / "ui-dev" / "README.md"
BROWSER_README = ROOT / "tools" / "browser" / "README.md"

NODE = shutil.which("node")
GIT = shutil.which("git")
pytestmark = [
    pytest.mark.skipif(NODE is None, reason="Node is not installed"),
    pytest.mark.skipif(GIT is None, reason="git is not installed"),
]

# The git of the user may sign commits, run hooks or ask for a template. These repositories need none of it.
CLEAN_GIT_ENV = {
    **os.environ,
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
}


def git(folder: Path, *args: str) -> str:
    assert GIT is not None
    result = subprocess.run(
        [
            GIT,
            "-C",
            str(folder),
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            *args,
        ],
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
        env=CLEAN_GIT_ENV,
    )
    assert result.returncode == 0, result.stderr
    return result.stdout


def make_worktree(folder: Path) -> Path:
    """A repository with two tracked files and one commit, as a worktree of the tag is."""
    folder.mkdir(parents=True)
    git(folder, "init", "-q")
    (folder / "page.html").write_text("old page\n")
    (folder / "keep.txt").write_text("kept\n")
    git(folder, "add", ".")
    git(folder, "commit", "-q", "-m", "the tag")
    return folder


def verdict(folder: Path) -> str:
    """What `assertOracleUnchanged(folder)` does: `unchanged`, or `refused: <message>`."""
    assert NODE is not None
    script = (
        'import { assertOracleUnchanged } from "./tools/ui-dev/lib.mjs";'
        "try {"
        "  assertOracleUnchanged(process.argv[1]);"
        '  console.log("unchanged");'
        "} catch (error) {"
        '  console.log("refused: " + error.message);'
        "}"
    )
    result = subprocess.run(
        [NODE, "--input-type=module", "-e", script, str(folder)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
        env=CLEAN_GIT_ENV,
    )
    assert result.returncode == 0, result.stderr
    return result.stdout.strip()


def test_a_worktree_with_no_change_starts(tmp_path: Path) -> None:
    assert verdict(make_worktree(tmp_path / "oracle")) == "unchanged"


def test_files_that_git_does_not_track_do_not_count(tmp_path: Path) -> None:
    """`uv sync` makes `.venv` in the worktree, and a run makes caches. Neither is a change of the tag."""
    oracle = make_worktree(tmp_path / "oracle")
    (oracle / ".venv" / "bin").mkdir(parents=True)
    (oracle / ".venv" / "bin" / "python").write_text("#!/bin/sh\n")
    (oracle / "__pycache__").mkdir()
    (oracle / "__pycache__" / "page.pyc").write_bytes(b"\0")
    (oracle / "notes.txt").write_text("not in the tag\n")
    assert verdict(oracle) == "unchanged"


def test_a_changed_file_stops_the_start_and_the_message_names_it(
    tmp_path: Path,
) -> None:
    oracle = make_worktree(tmp_path / "oracle")
    (oracle / "page.html").write_text("new page, copied in\n")
    answer = verdict(oracle)
    assert answer.startswith(
        f"refused: the oracle worktree {oracle} has changed files:"
    )
    assert " M page.html" in answer, "the status lines keep their two columns"
    assert "keep.txt" not in answer
    assert "python-oracle-final" in answer
    assert "tools/golden/README.md" in answer


def test_a_deleted_file_stops_the_start(tmp_path: Path) -> None:
    oracle = make_worktree(tmp_path / "oracle")
    (oracle / "keep.txt").unlink()
    answer = verdict(oracle)
    assert answer.startswith("refused:")
    assert " D keep.txt" in answer


def test_a_staged_change_stops_the_start(tmp_path: Path) -> None:
    oracle = make_worktree(tmp_path / "oracle")
    (oracle / "page.html").write_text("staged\n")
    git(oracle, "add", "page.html")
    answer = verdict(oracle)
    assert answer.startswith("refused:")
    assert "M  page.html" in answer


def test_the_start_goes_on_when_the_change_is_undone(tmp_path: Path) -> None:
    oracle = make_worktree(tmp_path / "oracle")
    (oracle / "page.html").write_text("changed\n")
    assert verdict(oracle).startswith("refused:")
    git(oracle, "checkout", "--", ".")
    assert verdict(oracle) == "unchanged"


def test_a_folder_that_is_no_worktree_is_not_looked_at(tmp_path: Path) -> None:
    """A plain copy of the tag has no git data, so there is nothing to compare it with."""
    plain = tmp_path / "plain-copy"
    plain.mkdir()
    (plain / "page.html").write_text("anything\n")
    assert verdict(plain) == "unchanged"


def test_a_copy_inside_another_repository_is_not_looked_at(tmp_path: Path) -> None:
    """Git would answer for the repository around the copy, which is not the oracle."""
    around = make_worktree(tmp_path / "around")
    (around / "page.html").write_text("the repository around has a change\n")
    copy = around / "copy-of-the-tag"
    copy.mkdir()
    (copy / "page.html").write_text("old page\n")
    assert verdict(copy) == "unchanged"


def test_this_checkout_is_never_refused() -> None:
    """The old layout used this checkout as the oracle, and a checkout is a place where files change."""
    assert verdict(ROOT) == "unchanged"


def test_start_oracle_looks_before_it_starts_the_process() -> None:
    text = LIB.read_text(encoding="utf-8")
    start = text.index("export async function startOracle(")
    body = text[start : text.index("const child = spawn(", start)]
    assert "assertOracleUnchanged(root);" in body
    assert body.index("assertOracleUnchanged(root);") > body.index("oraclePython(root)")


def test_the_readmes_say_that_a_changed_worktree_stops_the_start() -> None:
    ui_dev = UI_DEV_README.read_text(encoding="utf-8")
    browser = BROWSER_README.read_text(encoding="utf-8")
    assert re.search(r"\| `assertOracleUnchanged\(root\)` \|", ui_dev)
    assert "stops the start when a tracked file of the worktree has a change" in ui_dev
    assert "assertOracleUnchanged" in browser
    assert "stops the start when a tracked file of the worktree has a change" in browser
