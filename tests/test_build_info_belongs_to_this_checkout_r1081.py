"""R1081: the build info is the one of this project's own checkout, never that of a repository the installation sits in.

Why this exists
---------------
``process_meta.resolve_build_info()`` fills ``git_commit`` / ``git_branch`` / ``git_dirty`` of
``GET /api/system/health``, of the ``aiia_build_info`` metric and of the ``aiia://server/info`` resource, by
running ``git`` with the package directory as the working directory.  The docstring of the health route
says what an installation is to answer: ``unknown`` ("pip install / docker / pyinstaller have no
``.git``").  But ``git`` finds a repository by walking *up* from where it is run, so an installation that
sits inside another working tree answered for that tree:

* ``python -m venv .venv`` and ``pip install`` in the root of a project that is under git (the usual layout:
  ``<project>/.venv/lib/python3.x/site-packages/ai_intervention_agent``): the health page of the tool
  reported the commit, the branch and the dirtiness of the *user's project*;
* ``~/.cache/uv/...`` (``uvx``) with a home directory that is a repository (dotfiles), or a container image
  whose application directory is a clone: the same.

Wrong information, and a disclosure: the endpoints are open to whatever can reach the Web UI (the LAN, when
it is bound to ``0.0.0.0``), and the branch name of a private project is not theirs to read.  The first
request also ran three ``git`` processes, one of them ``git status`` of a repository that has nothing to do
with the tool (up to two seconds each).

What this module pins
---------------------
* a copy of the module that is not the source of a checkout (in ``site-packages``, in a cache directory, in
  an application directory, vendored into another project) reports ``unknown`` three times and does not start
  ``git`` at all, whatever repository it sits in;
* a copy that is the source of a checkout (``<root>/src/ai_intervention_agent`` next to this project's
  ``pyproject.toml`` and a ``.git``, which is a file in a linked worktree) reports that checkout's commit, branch
  and dirtiness, which is what the endpoints are for; the project name is compared the way pip does (case and
  ``-`` ``_`` ``.`` do not matter);
* a source tree without ``.git`` (an archive) or with a ``pyproject.toml`` that cannot be read reports ``unknown``
  and starts no ``git``; so does a copy that sits elsewhere in the checkout than ``src`` (it is not the source);
* the answer is found once per process: a tree that becomes a checkout later does not change it;
* this checkout, as it is, still reports a real commit.

Pattern: A + runtime (real ``git`` in temporary trees, the module loaded from each place).
"""

from __future__ import annotations

import importlib.util
import itertools
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import pytest

from ai_intervention_agent import process_meta as real_process_meta

SOURCE = Path(real_process_meta.__file__).resolve()
REPO_ROOT = SOURCE.parents[2]
UNKNOWN = {"git_commit": "unknown", "git_branch": "unknown", "git_dirty": "unknown"}
PYPROJECT = '[project]\nname = "{name}"\nversion = "0"\n'
_COUNTER = itertools.count()

pytestmark = pytest.mark.skipif(
    shutil.which("git") is None, reason="git is not installed"
)


def _git(tree: Path, *args: str) -> str:
    done = subprocess.run(
        ["git", "-C", str(tree), *args],
        check=True,
        capture_output=True,
        text=True,
        env={
            **os.environ,
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_SYSTEM": os.devnull,
            "GIT_AUTHOR_NAME": "t",
            "GIT_AUTHOR_EMAIL": "t@example.com",
            "GIT_COMMITTER_NAME": "t",
            "GIT_COMMITTER_EMAIL": "t@example.com",
        },
    )
    return done.stdout.strip()


def _repository(root: Path, *, branch: str = "main") -> Path:
    root.mkdir(parents=True, exist_ok=True)
    _git(root, "init", "-q", "-b", branch)
    return root


def _commit_all(root: Path) -> None:
    _git(root, "add", "-A")
    _git(root, "commit", "-q", "-m", "commit")


def _place(root: Path, directory: str) -> Path:
    """A copy of ``process_meta.py`` at ``root/directory``; returns the copy."""
    target = root / directory / "process_meta.py"
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(SOURCE, target)
    return target


def _module_at(path: Path) -> ModuleType:
    """A fresh instance of the module, loaded from ``path`` so that its ``__file__`` is there.

    The copy sits in a temporary repository that the test has just committed.  Python would write
    ``__pycache__/`` next to it, the repository would be dirty, and ``git_dirty`` would say ``yes``
    for a reason that has nothing to do with what is asked.  That happened wherever the environment
    did not set ``PYTHONDONTWRITEBYTECODE`` (a CI runner), so no bytecode is written here.
    """
    name = f"process_meta_r1081_{next(_COUNTER)}"
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    previous = sys.dont_write_bytecode
    sys.dont_write_bytecode = True
    try:
        spec.loader.exec_module(module)
    finally:
        sys.dont_write_bytecode = previous
    return module


def _checkout(root: Path, *, name: str = "ai-intervention-agent") -> Path:
    """``root/src/ai_intervention_agent/process_meta.py`` next to a ``pyproject.toml`` named ``name``."""
    (root).mkdir(parents=True, exist_ok=True)
    (root / "pyproject.toml").write_text(PYPROJECT.format(name=name), encoding="utf-8")
    return _place(root, "src/ai_intervention_agent")


@pytest.fixture
def git_calls(monkeypatch: pytest.MonkeyPatch) -> list[list[str]]:
    """Every ``git`` the module starts; each one fails as if git were not there."""
    calls: list[list[str]] = []

    def fake(args: list[str], **_: object) -> bytes:
        calls.append(list(args))
        raise FileNotFoundError("git")

    monkeypatch.setattr(subprocess, "check_output", fake)
    return calls


INSTALLED_PLACES = [
    ".venv/lib/python3.11/site-packages/ai_intervention_agent",
    ".cache/uv/archive-v0/abc123/lib/python3.12/site-packages/ai_intervention_agent",
    "usr/local/lib/python3.12/dist-packages/ai_intervention_agent",
    "app/ai_intervention_agent",
    "vendor/src/ai_intervention_agent",
]


class TestAnInstalledCopyDoesNotAskGit:
    @pytest.mark.parametrize("place", INSTALLED_PLACES)
    def test_inside_a_repository_it_reports_unknown(
        self, tmp_path: Path, place: str
    ) -> None:
        project = _repository(tmp_path / "project", branch="secret-feature")
        (project / "app.py").write_text("print('private')\n", encoding="utf-8")
        _commit_all(project)
        (project / "notes.txt").write_text("not committed\n", encoding="utf-8")
        copy = _place(project, place)
        assert _module_at(copy).resolve_build_info() == UNKNOWN

    @pytest.mark.parametrize("place", INSTALLED_PLACES)
    def test_it_does_not_start_git(
        self, tmp_path: Path, place: str, git_calls: list[list[str]]
    ) -> None:
        _repository(tmp_path / "project")
        copy = _place(tmp_path / "project", place)
        assert _module_at(copy).resolve_build_info() == UNKNOWN
        assert git_calls == []

    def test_a_vendored_copy_in_another_project_is_not_this_checkout(
        self, tmp_path: Path, git_calls: list[list[str]]
    ) -> None:
        root = _repository(tmp_path / "someone-elses-app")
        copy = _checkout(root, name="someone-elses-app")
        _commit_all(root)
        assert _module_at(copy).resolve_build_info() == UNKNOWN
        assert git_calls == []


class TestACheckoutReportsItself:
    def test_commit_branch_and_a_clean_tree(self, tmp_path: Path) -> None:
        root = _repository(tmp_path / "checkout", branch="release")
        copy = _checkout(root)
        _commit_all(root)
        assert _module_at(copy).resolve_build_info() == {
            "git_commit": _git(root, "rev-parse", "--short", "HEAD"),
            "git_branch": "release",
            "git_dirty": "no",
        }

    def test_loading_the_copy_leaves_no_bytecode_in_the_checkout(
        self, tmp_path: Path
    ) -> None:
        # The clean-tree test above means something only if loading the copy does not dirty the tree.
        root = _repository(tmp_path / "checkout", branch="release")
        copy = _checkout(root)
        _commit_all(root)
        _module_at(copy)
        assert list(root.rglob("*.pyc")) == []
        assert _git(root, "status", "--porcelain") == ""

    def test_an_uncommitted_file_makes_it_dirty(self, tmp_path: Path) -> None:
        root = _repository(tmp_path / "checkout", branch="release")
        copy = _checkout(root)
        _commit_all(root)
        (root / "scratch.txt").write_text("x\n", encoding="utf-8")
        assert _module_at(copy).resolve_build_info()["git_dirty"] == "yes"

    def test_a_linked_worktree_is_a_checkout_too(self, tmp_path: Path) -> None:
        root = _repository(tmp_path / "checkout", branch="release")
        _checkout(root)
        _commit_all(root)
        worktree = tmp_path / "worktree"
        _git(root, "worktree", "add", "-q", "-b", "feature", str(worktree))
        assert (worktree / ".git").is_file()
        copy = worktree / "src" / "ai_intervention_agent" / "process_meta.py"
        info = _module_at(copy).resolve_build_info()
        assert info["git_branch"] == "feature"
        assert info["git_commit"] == _git(worktree, "rev-parse", "--short", "HEAD")

    @pytest.mark.parametrize("name", ["AI_Intervention.Agent", "ai_intervention_agent"])
    def test_the_project_name_is_compared_the_way_pip_does(
        self, tmp_path: Path, name: str, git_calls: list[list[str]]
    ) -> None:
        copy = _checkout(_repository(tmp_path / "checkout"), name=name)
        _module_at(copy).resolve_build_info()
        assert [call[:2] for call in git_calls][:2] == [
            ["git", "rev-parse"],
            ["git", "rev-parse"],
        ]

    def test_this_checkout_still_reports_a_commit(self) -> None:
        if not (REPO_ROOT / ".git").exists():
            pytest.skip("not a git checkout (an archive or an sdist)")
        info = _module_at(SOURCE).resolve_build_info()
        assert re.fullmatch(r"[0-9a-f]{7,40}", info["git_commit"]), info
        assert info["git_branch"] != "unknown"
        assert info["git_dirty"] in {"yes", "no"}


class TestATreeThatCannotBeAskedIsUnknown:
    def test_a_source_tree_without_git_starts_no_git(
        self, tmp_path: Path, git_calls: list[list[str]]
    ) -> None:
        copy = _checkout(tmp_path / "archive")
        assert _module_at(copy).resolve_build_info() == UNKNOWN
        assert git_calls == []

    @pytest.mark.parametrize(
        "text",
        [
            "[project\nname = ",
            "",
            "[tool.other]\nx = 1\n",
            "[project]\nversion = '0'\n",
        ],
    )
    def test_an_unreadable_or_nameless_pyproject_is_unknown(
        self, tmp_path: Path, text: str, git_calls: list[list[str]]
    ) -> None:
        root = _repository(tmp_path / "checkout")
        copy = _checkout(root)
        (root / "pyproject.toml").write_text(text, encoding="utf-8")
        assert _module_at(copy).resolve_build_info() == UNKNOWN
        assert git_calls == []

    def test_a_checkout_without_a_pyproject_is_unknown(
        self, tmp_path: Path, git_calls: list[list[str]]
    ) -> None:
        root = _repository(tmp_path / "checkout")
        copy = _checkout(root)
        (root / "pyproject.toml").unlink()
        assert _module_at(copy).resolve_build_info() == UNKNOWN
        assert git_calls == []

    @pytest.mark.parametrize("place", ["build/ai_intervention_agent", "docs/pkg"])
    def test_a_copy_elsewhere_in_the_checkout_is_not_its_source(
        self, tmp_path: Path, place: str, git_calls: list[list[str]]
    ) -> None:
        root = _repository(tmp_path / "checkout")
        _checkout(root)
        copy = _place(root, place)
        assert _module_at(copy).resolve_build_info() == UNKNOWN
        assert git_calls == []


class TestTheAnswerIsFoundOnce:
    def test_the_caller_cannot_change_it(
        self, tmp_path: Path, git_calls: list[list[str]]
    ) -> None:
        module = _module_at(_place(tmp_path / "somewhere", "site-packages/pkg"))
        first = module.resolve_build_info()
        first["git_commit"] = "polluted"
        assert module.resolve_build_info() == UNKNOWN
        assert git_calls == []

    def test_a_tree_that_becomes_a_checkout_later_does_not_change_it(
        self, tmp_path: Path
    ) -> None:
        root = tmp_path / "tree"
        copy = _checkout(root)
        module = _module_at(copy)
        assert module.resolve_build_info() == UNKNOWN
        _repository(root, branch="release")
        _commit_all(root)
        assert module.resolve_build_info() == UNKNOWN
        # the control: the tree is a checkout now, a process that starts here is told so
        assert _module_at(copy).resolve_build_info()["git_branch"] == "release"
