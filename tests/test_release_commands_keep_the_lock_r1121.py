"""The release path must not rewrite ``uv.lock`` either.

Many machines set a PyPI mirror as the default index in the user-level uv config. Under that
config, a ``uv run`` without ``--frozen`` locks the project again and turns every registry entry
and download URL of ``uv.lock`` into a mirror URL, and a ``uv lock --check`` calls the committed
lock outdated. The Makefile, the hooks and the audit already keep the lock as it is. This file
covers what was left on the way to a release: the usage line of ``bump_version.py``, the fix
commands that the CVE check prints, the release pages, and a hook that stops a commit of a lock
that names a mirror.
"""

from __future__ import annotations

import re
import shlex
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

from scripts import check_tag_push_safety

REPO_ROOT = Path(__file__).resolve().parents[1]
HOOKS = REPO_ROOT / ".pre-commit-config.yaml"

PUBLIC_INDEX = "--default-index https://pypi.org/simple"
RELEASE_PAGES = [
    "docs/release-checklist.md",
    "docs/release-recovery.md",
    "docs/release-recovery.zh-CN.md",
    "docs/workflow.md",
    "docs/workflow.zh-CN.md",
]
HOOK_ID = "check-uv-lock-is-public"


def uv_lock_commands(text: str) -> list[str]:
    """The lines of a page that run ``uv lock``, with or without ``env -u ...`` before it."""
    return [
        line.strip()
        for line in text.splitlines()
        if re.match(r"^\s*(env\s+(-u\s+\w+\s+)*)?uv lock\b", line)
    ]


def not_public(commands: list[str]) -> list[str]:
    """The ``uv lock`` commands that neither lift the freeze nor name the public index."""
    return [
        command
        for command in commands
        if not (
            command.startswith("env -u UV_FROZEN uv lock") and PUBLIC_INDEX in command
        )
    ]


def the_hook() -> dict[str, object]:
    config = yaml.safe_load(HOOKS.read_text(encoding="utf-8"))
    found = [
        hook
        for repo in config["repos"]
        for hook in repo["hooks"]
        if hook["id"] == HOOK_ID
    ]
    assert len(found) == 1, f"expected one {HOOK_ID} hook, found {len(found)}"
    return found[0]


def hook_pytest_arguments() -> list[str]:
    """What the hook gives to ``pytest``: the words after the word ``pytest`` in its entry."""
    words = shlex.split(str(the_hook()["entry"]))
    return words[words.index("pytest") + 1 :]


class TestTheBumpScript:
    """``bump_version.py`` names its own command with the freeze, and starts nothing else."""

    def test_the_usage_line_of_the_help_text_has_the_freeze(self) -> None:
        text = (REPO_ROOT / "scripts" / "bump_version.py").read_text(encoding="utf-8")

        assert "uv run --frozen python scripts/bump_version.py X.Y.Z" in text
        assert "uv run python scripts/bump_version.py" not in text

    def test_it_starts_no_other_command(self) -> None:
        # The gate it used to start (scripts/ci_gate.py) is gone. The CI jobs run those checks.
        text = (REPO_ROOT / "scripts" / "bump_version.py").read_text(encoding="utf-8")

        assert "subprocess" not in text
        assert "ci_gate" not in text


class TestTheCveHint:
    def test_the_fix_commands_keep_the_lock_public_and_frozen(
        self, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
    ) -> None:
        alert = {
            "number": 1,
            "severity": "high",
            "package": "p",
            "ghsa": "g",
            "summary": "s",
        }
        monkeypatch.setattr(check_tag_push_safety, "_gh_available", lambda: True)
        monkeypatch.setattr(
            check_tag_push_safety, "_parse_origin_owner_repo", lambda remote: ("o", "r")
        )
        monkeypatch.setattr(
            check_tag_push_safety, "_query_open_alerts", lambda *args: [alert]
        )

        status, _ = check_tag_push_safety._check_cve_gate()

        hint = capsys.readouterr().err
        assert status == 1
        assert f"env -u UV_FROZEN uv lock {PUBLIC_INDEX}" in hint
        assert "--upgrade-package <pkg>" in hint
        assert "uv sync --frozen --dev" in hint
        assert "uv run --frozen pytest -W error -q" in hint
        assert "uv lock --upgrade-package" not in hint


class TestTheReleasePages:
    @pytest.mark.parametrize("page", RELEASE_PAGES)
    def test_the_page_tells_the_reader_to_export_the_freeze(self, page: str) -> None:
        text = (REPO_ROOT / page).read_text(encoding="utf-8")

        assert "export UV_FROZEN=1" in text

    @pytest.mark.parametrize("page", RELEASE_PAGES)
    def test_every_uv_lock_command_lifts_the_freeze_and_names_the_public_index(
        self, page: str
    ) -> None:
        text = (REPO_ROOT / page).read_text(encoding="utf-8")

        assert not_public(uv_lock_commands(text)) == []

    @pytest.mark.parametrize(
        "page", ["docs/release-recovery.md", "docs/release-recovery.zh-CN.md"]
    )
    def test_the_recovery_pages_have_the_check_and_the_upgrade(self, page: str) -> None:
        text = (REPO_ROOT / page).read_text(encoding="utf-8")
        commands = uv_lock_commands(text)

        assert len(commands) == 2, commands
        assert any("--check" in command for command in commands)
        assert any("--upgrade-package" in command for command in commands)

    def test_the_scanner_tells_the_forms_apart(self) -> None:
        assert uv_lock_commands("Run `uv lock` first, then `make install`.\n") == []
        assert not_public(uv_lock_commands("uv lock --check\n")) == ["uv lock --check"]
        assert not_public(
            uv_lock_commands(f"uv lock {PUBLIC_INDEX} --upgrade-package x\n")
        ) == [f"uv lock {PUBLIC_INDEX} --upgrade-package x"]
        assert not_public(uv_lock_commands("env -u UV_FROZEN uv lock --check\n")) == [
            "env -u UV_FROZEN uv lock --check"
        ]
        assert (
            not_public(
                uv_lock_commands(
                    f"env -u UV_FROZEN uv lock {PUBLIC_INDEX} --upgrade-package x\n"
                )
            )
            == []
        )


class TestTheLockHook:
    def test_it_runs_when_the_lock_is_staged_and_only_then(self) -> None:
        hook = the_hook()
        pattern = str(hook["files"])

        assert re.search(pattern, "uv.lock")
        assert not re.search(pattern, "packages/vscode/uv.lock")
        assert not re.search(pattern, "docs/uv.lock.md")
        assert not re.search(pattern, "uv.lock.bak")
        assert hook["pass_filenames"] is False
        assert hook["language"] == "system"

    def test_its_command_keeps_the_freeze(self) -> None:
        assert str(the_hook()["entry"]).startswith("uv run --frozen pytest ")

    def test_its_selector_runs_the_public_lock_tests_and_they_pass(self) -> None:
        done = subprocess.run(
            [sys.executable, "-m", "pytest", *hook_pytest_arguments()],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )

        assert done.returncode == 0, done.stdout + done.stderr
        summary = re.search(r"(\d+) passed", done.stdout)
        assert summary is not None, done.stdout
        assert int(summary.group(1)) >= 3
        assert "failed" not in done.stdout
