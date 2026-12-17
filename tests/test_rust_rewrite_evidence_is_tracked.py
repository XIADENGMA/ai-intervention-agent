"""Nothing under `docs/rust-rewrite/` may be missing from git, and every path that the records name must exist in it.

`.gitignore` skips `*.log` and `logs/`. The evidence of the Rust rewrite is made of logs, so a commit made with
`git add -A` leaves them on the disk of the author and out of the tree of every reader (round 10b did that to 467 of
its logs, and the review of round 11 found it). Two more ways to leave a record out came up in round 12: a file that
is new and not ignored, which `git status` shows and a hurried commit can skip, and a path that a text names and
that exists nowhere, neither on the disk nor in a commit. Round 13 added two more states that `git ls-files --others`
does not list: a tracked record that is gone from the disk, and a record that was added with `git add -N` (intent to
add: the index holds an empty placeholder and the content is in no commit until a real `git add`). Round 14 added a
sixth: a record that was staged for deletion (`git rm`, or `git add -A` after the file was lost), which the test of
round 13 cannot see because the index no longer lists it. The six tests below look at each:

- No file under `docs/rust-rewrite/` is ignored by `.gitignore`. A log has to be added with `git add -f`.
- No file under `docs/rust-rewrite/` is untracked. A new record is added (`git add`) before the tests run.
- No tracked file under `docs/rust-rewrite/` is gone from the disk (`git ls-files --deleted`).
- No file under `docs/rust-rewrite/` is only an intent to add (`git diff --diff-filter=A`: a path that the work tree
  has and the index holds as a placeholder).
- No tracked file under `docs/rust-rewrite/` is staged for deletion (`git diff --cached -M --diff-filter=D`: a path
  that `HEAD` has and the index does not; a rename is no deletion). A deletion that is on purpose is staged and
  committed with this test left out (`-k "not staged_for_deletion"`); the test is there so that nobody commits one
  by accident.
- `tracked-check.py` (kept as `docs/rust-rewrite/evidence/final/scripts/tracked-check.py.txt`) reads the audit and
  every `README.md` and `README.txt` under `docs/rust-rewrite` and exits 1 when a path that they name exists on the
  disk and is not tracked, or looks like a file and matches no tracked path and is not on its list of names that are
  no files. A line suffix (`name.md:12`, `name.md:12-30`) or an anchor (`name.md#part`) is cut off before the name is
  looked up (round 14). It does not read `PLAN.md`, the notes in `api/`, the briefs, the reports of the reviewers or
  `decisions.tsv`, and it reads a token without a `/` as a file name only when it ends in one of a closed list of
  extensions (in any letter case).

Two more tests run that script on a small work tree that they build in a temporary folder. A checkout where the program
has run holds a `config.toml` and a `logs/` at its root that `.gitignore` skips, and a README names both. The script
leaves such a path out when it is outside `docs/rust-rewrite` and ignored (it failed on that before), and it still
fails on an ignored log inside `docs/rust-rewrite`, which is the lost log that the first test is about.

Limits, on purpose: the tests look at which files git knows, not at what is in them. A tracked record that was changed
on the disk and not staged (`git status` shows ` M`) passes, and so does a staged record whose content differs from the
commit. The commit that holds the records is the one that is checked, and a reader sees the commit. A deletion that is
already in a commit is no state of the work tree and no test sees it: a commit that removes a record passes, and a
reader sees the removal in the commit. The check reads backtick tokens only: a path in a link of Markdown without
backticks, a name with a space and a name that ends in an extension that is not on the list pass.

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


def test_no_tracked_file_of_the_rust_rewrite_records_is_gone_from_the_disk() -> None:
    _work_tree_with_records()
    listed = _git("ls-files", "--deleted", "--", EVIDENCE)
    assert listed.returncode == 0, listed.stderr
    gone = [name for name in listed.stdout.splitlines() if not _is_litter(name)]
    assert gone == [], (
        f"{len(gone)} tracked file(s) under {EVIDENCE}/ are gone from the disk. "
        f"Restore them (`git checkout -- <path>`) or stage the removal (`git rm`). The first: {gone[:5]}"
    )


def test_no_file_of_the_rust_rewrite_records_is_only_an_intent_to_add() -> None:
    _work_tree_with_records()
    listed = _git("diff", "--name-only", "--diff-filter=A", "--", EVIDENCE)
    assert listed.returncode == 0, listed.stderr
    placeholders = [name for name in listed.stdout.splitlines() if not _is_litter(name)]
    assert placeholders == [], (
        f"{len(placeholders)} file(s) under {EVIDENCE}/ are only an intent to add (`git add -N`): the index holds an "
        f"empty placeholder and no commit gets the content. Add them with `git add`. The first: {placeholders[:5]}"
    )


def test_no_tracked_file_of_the_rust_rewrite_records_is_staged_for_deletion() -> None:
    _work_tree_with_records()
    if _git("rev-parse", "--verify", "--quiet", "HEAD").returncode != 0:
        pytest.skip("the repository has no commit yet")
    listed = _git(
        "diff", "--cached", "-M", "--name-only", "--diff-filter=D", "--", EVIDENCE
    )
    assert listed.returncode == 0, listed.stderr
    removed = [name for name in listed.stdout.splitlines() if not _is_litter(name)]
    assert removed == [], (
        f"{len(removed)} file(s) under {EVIDENCE}/ are in HEAD and staged for deletion, so the next commit drops them. "
        f"Restore them (`git restore --staged --worktree -- <path>`), or, when the deletion is on purpose, commit it with "
        f'this test left out (-k "not staged_for_deletion"). The first: {removed[:5]}'
    )


def _repo_with_readme(tmp_path: Path, readme: str) -> Path:
    """A work tree whose one README is `readme`, with `config.toml` and `logs/` tracked once each under the records.

    Both names then match a tracked path, so only the state of the disk decides the check.
    """
    git = shutil.which("git")
    if git is None:
        pytest.skip("git is not installed")
    repo = tmp_path / "repo"
    sample = repo / EVIDENCE / "evidence/sample"
    (sample / "logs").mkdir(parents=True)
    (sample / "config.toml").write_text("a = 1\n", encoding="utf-8")
    (sample / "logs" / "kept.txt").write_text("kept\n", encoding="utf-8")
    (repo / EVIDENCE / "README.md").write_text(readme, encoding="utf-8")
    (repo / ".gitignore").write_text("/config.toml\n/logs/\n*.log\n", encoding="utf-8")
    subprocess.run([git, "-C", str(repo), "init", "-q"], check=True, timeout=60)
    subprocess.run([git, "-C", str(repo), "add", "-A"], check=True, timeout=60)
    return repo


def _run_check(repo: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(CHECK), str(repo), str(repo / EVIDENCE / "README.md")],
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )


def test_a_file_that_a_run_made_outside_the_records_is_no_missing_record(
    tmp_path: Path,
) -> None:
    """A checkout where the program has run holds an ignored `config.toml` and `logs/`. A README names them. No record."""
    if not CHECK.is_file():
        pytest.skip("the check script of the records is not here")
    repo = _repo_with_readme(
        tmp_path, "The program writes `config.toml` and `logs/` where it runs.\n"
    )
    (repo / "config.toml").write_text("b = 2\n", encoding="utf-8")
    (repo / "logs").mkdir()
    (repo / "logs" / "run.txt").write_text("a line\n", encoding="utf-8")
    done = _run_check(repo)
    assert done.returncode == 0, done.stdout[-2000:] + done.stderr[-1000:]


def test_a_log_that_gitignore_skips_inside_the_records_still_fails_the_check(
    tmp_path: Path,
) -> None:
    """Inside `docs/rust-rewrite` nothing is left out: an ignored log that a README names is the lost log of round 10b."""
    if not CHECK.is_file():
        pytest.skip("the check script of the records is not here")
    repo = _repo_with_readme(tmp_path, "The record: `evidence/sample/run.log`.\n")
    (repo / EVIDENCE / "evidence/sample/run.log").write_text("lost\n", encoding="utf-8")
    done = _run_check(repo)
    assert done.returncode == 1, done.stdout[-2000:] + done.stderr[-1000:]
    assert "NOT TRACKED  evidence/sample/run.log" in done.stdout, done.stdout[-2000:]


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
