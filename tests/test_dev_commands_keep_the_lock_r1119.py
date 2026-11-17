"""The Makefile and the pre-commit hooks must not rewrite ``uv.lock``.

Many machines set a PyPI mirror as the default index in the user-level uv config. Under that
config, a ``uv run``, ``uv sync`` or ``uv export`` without ``--frozen`` locks the project
again: every registry entry and download URL of ``uv.lock`` turns into a mirror URL, and the
``size`` and ``upload-time`` fields disappear (a real run changed about 3000 lines). A later
``git add -u`` then commits the rewrite. The CI gate already freezes in ``--ci`` mode.

These tests do the same for the commands that a developer starts: every recipe of the
Makefile, every local pre-commit hook, and the ``uv export`` of the dependency audit.
``--frozen`` on one command does not reach the ``uv`` calls that a script makes, so the
Makefile also exports ``UV_FROZEN``.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from pathlib import Path

import pytest
import yaml

from scripts import dependency_audit

REPO_ROOT = Path(__file__).resolve().parents[1]
MAKEFILE = REPO_ROOT / "Makefile"
HOOKS = REPO_ROOT / ".pre-commit-config.yaml"

# The uv subcommands that lock the project again unless they get ``--frozen``.
LOCKING_SUBCOMMANDS = {"run", "sync", "export", "tree"}
# Each file has more locking commands than these floors. A parse that finds nothing
# must not pass.
MIN_MAKEFILE_COMMANDS = 12
MIN_HOOK_COMMANDS = 10


def locking_commands(line: str) -> list[list[str]]:
    """The ``uv`` commands of one shell line that can lock the project again, as word lists."""
    found: list[list[str]] = []
    for part in re.split(r"&&|[;|]", line):
        words = part.strip().lstrip("@-+").split()
        if len(words) >= 2 and words[0] == "uv" and words[1] in LOCKING_SUBCOMMANDS:
            found.append(words)
    return found


def unfrozen(lines: list[str]) -> list[str]:
    """The locking ``uv`` commands in these lines that lack ``--frozen``."""
    return [
        " ".join(words)
        for line in lines
        for words in locking_commands(line)
        if "--frozen" not in words
    ]


def recipe_lines(text: str) -> list[str]:
    """The lines of every recipe of a Makefile."""
    return [line.strip() for line in text.splitlines() if line.startswith("\t")]


def recipes(text: str) -> dict[str, list[str]]:
    """Each target of a Makefile with the lines of its recipe."""
    found: dict[str, list[str]] = {}
    target: str | None = None
    for line in text.splitlines():
        if line.startswith("\t"):
            if target is not None:
                found[target].append(line.strip())
            continue
        match = re.match(r"^([A-Za-z0-9_-]+):(?!=)", line)
        if match:
            target = match.group(1)
            found[target] = []
        elif line.strip() and not line.startswith("#"):
            target = None
    return found


def hook_entries(text: str) -> list[str]:
    """The ``entry`` of every pre-commit hook that has one."""
    config = yaml.safe_load(text)
    return [
        hook["entry"]
        for repo in config["repos"]
        for hook in repo["hooks"]
        if "entry" in hook
    ]


def clean_env(**extra: str) -> dict[str, str]:
    """The environment of this process without the variables that change what ``make`` or uv do."""
    env = {
        key: value
        for key, value in os.environ.items()
        if key not in {"UV_FROZEN", "MAKEFLAGS", "MFLAGS", "MAKELEVEL"}
    }
    env.update(extra)
    return env


class TestTheMakefile:
    def test_every_uv_command_of_a_recipe_has_the_freeze(self) -> None:
        lines = recipe_lines(MAKEFILE.read_text(encoding="utf-8"))
        commands = [words for line in lines for words in locking_commands(line)]

        assert len(commands) >= MIN_MAKEFILE_COMMANDS, (
            f"the Makefile has only {len(commands)} uv commands; the test no longer covers it"
        )
        assert unfrozen(lines) == []

    @pytest.mark.skipif(shutil.which("make") is None, reason="make is not installed")
    def test_make_itself_prints_only_frozen_uv_commands(self) -> None:
        # The dry run shows what make would run, after it expanded every variable.
        text = MAKEFILE.read_text(encoding="utf-8")
        match = re.search(r"^\.PHONY:\s*(.*)$", text, flags=re.MULTILINE)
        assert match is not None
        targets = [t for t in match.group(1).split() if t not in {"help", "clean"}]
        assert len(targets) >= 10

        result = subprocess.run(
            ["make", "-n", *targets],
            cwd=REPO_ROOT,
            env=clean_env(),
            capture_output=True,
            text=True,
            timeout=60,
        )

        assert result.returncode == 0, result.stderr
        printed = result.stdout.splitlines()
        assert len([w for line in printed for w in locking_commands(line)]) >= (
            MIN_MAKEFILE_COMMANDS
        )
        assert unfrozen(printed) == []

    @pytest.mark.skipif(shutil.which("make") is None, reason="make is not installed")
    def test_the_makefile_exports_the_freeze_to_what_a_recipe_runs(
        self, tmp_path: Path
    ) -> None:
        # A second makefile adds one target. Its recipe shows the environment that
        # make gives to every command it starts, including a script that calls uv.
        show = tmp_path / "show.mk"
        show.write_text("show-freeze:\n\t@printf '%s' \"$$UV_FROZEN\"\n")

        result = subprocess.run(
            ["make", "-s", "-f", str(MAKEFILE), "-f", str(show), "show-freeze"],
            cwd=REPO_ROOT,
            env=clean_env(),
            capture_output=True,
            text=True,
            timeout=60,
        )

        assert result.returncode == 0, result.stderr
        assert result.stdout == "1"


# A stand-in for uv. It writes what uv would have seen: the freeze variable and the arguments.
FAKE_UV = """#!/bin/sh
printf '%s\\n%s\\n' "${UV_FROZEN-<unset>}" "$*" > "$RECORD"
"""


class TestTheLockTarget:
    """``make lock`` is the one way to change ``uv.lock``, and it must not take a mirror URL."""

    def test_the_lock_recipe_is_the_only_line_that_lifts_the_freeze(self) -> None:
        by_target = recipes(MAKEFILE.read_text(encoding="utf-8"))
        lifting = {
            target: [line for line in lines if "UV_FROZEN" in line]
            for target, lines in by_target.items()
        }

        assert {target: lines for target, lines in lifting.items() if lines} == {
            "lock": ["env -u UV_FROZEN uv lock --default-index https://pypi.org/simple"]
        }

    @pytest.mark.skipif(shutil.which("make") is None, reason="make is not installed")
    @pytest.mark.parametrize(
        ("target", "freeze", "arguments"),
        [
            ("lock", "<unset>", "lock --default-index https://pypi.org/simple"),
            ("install", "1", "sync --frozen --all-groups"),
            ("test", "1", "run --frozen pytest -q"),
        ],
    )
    def test_make_starts_uv_with_the_freeze_that_the_target_needs(
        self, tmp_path: Path, target: str, freeze: str, arguments: str
    ) -> None:
        # The Makefile is copied into an empty directory and a stand-in is first on the PATH,
        # so no uv command of this repository runs, whatever the target does.
        shim = tmp_path / "bin"
        shim.mkdir()
        fake = shim / "uv"
        fake.write_text(FAKE_UV)
        fake.chmod(0o755)
        work = tmp_path / "work"
        work.mkdir()
        shutil.copy2(MAKEFILE, work / "Makefile")
        record = tmp_path / "record.txt"

        result = subprocess.run(
            ["make", "-s", target],
            cwd=work,
            env=clean_env(
                PATH=f"{shim}{os.pathsep}{os.environ['PATH']}", RECORD=str(record)
            ),
            capture_output=True,
            text=True,
            timeout=60,
        )

        assert result.returncode == 0, result.stderr
        assert record.read_text(encoding="utf-8").splitlines() == [freeze, arguments]


class TestThePreCommitHooks:
    def test_every_hook_that_runs_uv_has_the_freeze(self) -> None:
        entries = hook_entries(HOOKS.read_text(encoding="utf-8"))
        commands = [words for entry in entries for words in locking_commands(entry)]

        assert len(commands) >= MIN_HOOK_COMMANDS, (
            f"the hooks have only {len(commands)} uv commands; the test no longer covers them"
        )
        assert unfrozen(entries) == []


class TestTheDependencyAudit:
    def test_the_export_command_has_the_freeze(self) -> None:
        assert "--frozen" in dependency_audit._python_requirements_export_cmd()

    @pytest.mark.skipif(shutil.which("uv") is None, reason="uv is not installed")
    def test_the_export_reads_the_committed_lock_and_leaves_it_alone(
        self, tmp_path: Path
    ) -> None:
        for name in ("pyproject.toml", "uv.lock"):
            shutil.copy2(REPO_ROOT / name, tmp_path / name)
        # Make the lock out of date on purpose: the project asks for a package it lacks.
        pyproject = tmp_path / "pyproject.toml"
        stale, count = re.subn(
            r"^dependencies = \[\n",
            'dependencies = [\n    "package-the-lock-does-not-know-zz9>=1",\n',
            pyproject.read_text(encoding="utf-8"),
            count=1,
            flags=re.MULTILINE,
        )
        assert count == 1, "pyproject.toml has no `dependencies = [` line to change"
        pyproject.write_text(stale, encoding="utf-8")
        lock_before = (tmp_path / "uv.lock").read_bytes()

        result = subprocess.run(
            dependency_audit._python_requirements_export_cmd(),
            cwd=tmp_path,
            env=clean_env(UV_NO_CONFIG="1"),
            capture_output=True,
            text=True,
            timeout=120,
        )

        assert result.returncode == 0, result.stderr
        assert (tmp_path / "uv.lock").read_bytes() == lock_before
        assert "package-the-lock-does-not-know" not in result.stdout
        assert result.stdout.count("==") > 50, "the export lists too few requirements"


class TestTheScannersTellTheDifference:
    def test_a_locking_command_is_found_with_or_without_the_freeze(self) -> None:
        assert locking_commands("uv run --frozen pytest -q") == [
            ["uv", "run", "--frozen", "pytest", "-q"]
        ]
        assert unfrozen(["uv run --frozen pytest -q"]) == []
        assert unfrozen(["uv run pytest -q"]) == ["uv run pytest -q"]
        assert unfrozen(["uv sync --all-groups"]) == ["uv sync --all-groups"]
        assert unfrozen(["uv export --no-hashes"]) == ["uv export --no-hashes"]
        assert unfrozen(["uv tree"]) == ["uv tree"]

    def test_a_modifier_a_chain_and_a_pipe_do_not_hide_a_command(self) -> None:
        assert unfrozen(["@uv run ruff check ."]) == ["uv run ruff check ."]
        assert unfrozen(["-uv run ruff check ."]) == ["uv run ruff check ."]
        assert unfrozen(["cd x && uv run a; uv run --frozen b"]) == ["uv run a"]
        assert unfrozen(["uv run --frozen a || uv run b"]) == ["uv run b"]
        assert unfrozen(["uv run --frozen a | uv run b"]) == ["uv run b"]

    def test_other_words_and_other_programs_are_not_uv_commands(self) -> None:
        assert unfrozen(['@echo "uv run pytest"']) == []
        assert unfrozen(["uvx pip-audit -r x"]) == []
        assert unfrozen(["uv lock"]) == []
        assert unfrozen(["uv"]) == []
        assert unfrozen(["myuv run x"]) == []
        assert unfrozen(["echo uv run x"]) == []

    def test_the_readers_find_the_recipes_and_the_hook_entries(self) -> None:
        text = "a:\n\tuv run x\n\n# c\nb:\n\t@uv run z\n"
        assert recipe_lines(text) == ["uv run x", "@uv run z"]
        assert recipes(text) == {"a": ["uv run x"], "b": ["@uv run z"]}
        # A variable line is not a target, and it ends the recipe above it.
        assert recipes(
            "export V := 1\nc: a b\n\tone\nW := 2\n\ttwo\nX:=3\n\tthree\n"
        ) == {"c": ["one"]}
        config = (
            "repos:\n"
            "  - repo: local\n"
            "    hooks:\n"
            "      - id: one\n"
            "        entry: uv run a\n"
            "      - id: two\n"
            "  - repo: https://example.test/x\n"
            "    hooks:\n"
            "      - id: three\n"
            "        entry: uv run --frozen b\n"
        )
        assert hook_entries(config) == ["uv run a", "uv run --frozen b"]

    def test_the_clean_environment_drops_what_would_change_the_result(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        for name in ("UV_FROZEN", "MAKEFLAGS", "MFLAGS", "MAKELEVEL"):
            monkeypatch.setenv(name, "x")
        monkeypatch.setenv("KEEP_ME", "y")

        env = clean_env(UV_NO_CONFIG="1")

        assert not {"UV_FROZEN", "MAKEFLAGS", "MFLAGS", "MAKELEVEL"} & set(env)
        assert env["KEEP_ME"] == "y"
        assert env["UV_NO_CONFIG"] == "1"
