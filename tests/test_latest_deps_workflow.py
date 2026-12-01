"""The weekly workflow that tests the newest dependencies.

``test.yml`` installs the versions in ``uv.lock``. People who run ``uvx`` get the newest
versions that the ranges in ``pyproject.toml`` allow. ``latest-deps.yml`` tests that
second set once a week. These checks keep it doing that. It re-resolves. It checks that
the new versions stay installed while the tests run. It runs on the oldest and the newest
Python of test.yml, and on any newer one. It holds no more rights than a test run needs.

The self-check exists because one test runs ``uv run --frozen pytest --collect-only``.
``uv run`` brings the environment back to ``uv.lock``, so that test alone would replace
the new versions with the locked ones in the middle of the run.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest
import yaml

WORKFLOWS = Path(__file__).resolve().parent.parent / ".github" / "workflows"
LATEST = WORKFLOWS / "latest-deps.yml"
TESTS = WORKFLOWS / "test.yml"

#: A stand-in for ``uv``. ``pip freeze`` prints the file that FAKE_FREEZE_FILE names and
#: fails when the file is missing. Every other command succeeds.
FAKE_UV = """\
#!/bin/bash
if [ "$1" = "pip" ] && [ "$2" = "freeze" ]; then
  cat "$FAKE_FREEZE_FILE" || exit 1
fi
exit 0
"""


def load(path: Path) -> dict[Any, Any]:
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert isinstance(data, dict)
    return data


def triggers(workflow: dict[Any, Any]) -> dict[str, Any]:
    # PyYAML reads a bare ``on`` key as the boolean True.
    return workflow["on"] if "on" in workflow else workflow[True]


def only_job(workflow: dict[str, Any]) -> dict[str, Any]:
    (job,) = workflow["jobs"].values()
    return job


def steps_of(workflow: dict[str, Any]) -> list[dict[str, Any]]:
    return only_job(workflow)["steps"]


def commands(workflow: dict[str, Any]) -> list[str]:
    return [step["run"] for step in steps_of(workflow) if "run" in step]


def step_running(workflow: dict[str, Any], text: str) -> dict[str, Any]:
    (found,) = [step for step in steps_of(workflow) if text in step.get("run", "")]
    return found


def python_versions(workflow: dict[str, Any]) -> list[str]:
    return list(only_job(workflow)["strategy"]["matrix"]["python-version"])


def version_key(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in version.split("."))


def test_runs_once_a_week_and_on_demand() -> None:
    found = triggers(load(LATEST))
    assert set(found) == {"schedule", "workflow_dispatch"}, (
        "a push or a pull request must not wait for a run on the newest versions"
    )
    (entry,) = found["schedule"]
    minute, hour, day_of_month, month, day_of_week = entry["cron"].split()
    assert (day_of_month, month) == ("*", "*")
    assert day_of_week.isdigit(), "the run repeats once a week, on one day"
    assert minute.isdigit() and hour.isdigit()
    assert minute != "0", "GitHub queues scheduled runs longest at the top of the hour"


def test_resolves_again_instead_of_reading_the_lock() -> None:
    installs = [command for command in commands(load(LATEST)) if "uv sync" in command]
    assert installs, "one step has to install the dependencies"
    for command in installs:
        assert "--upgrade" in command, "without it uv installs the versions in uv.lock"
        assert "--frozen" not in command
        assert "--locked" not in command
        assert "uv pip freeze" in command, (
            "the self-check needs a snapshot to compare with"
        )
        assert command.index("uv sync") < command.index("uv pip freeze"), (
            "the snapshot has to list the new versions, so it comes after the upgrade"
        )


def test_runs_the_tests_on_the_environment_it_just_built() -> None:
    runs = [command for command in commands(load(LATEST)) if "uv run" in command]
    assert any("pytest" in command for command in runs), (
        "the workflow has to run pytest"
    )
    for command in runs:
        assert "--no-sync" in command, "uv run would sync the environment again"


def test_the_self_check_comes_after_the_tests_and_runs_when_they_fail() -> None:
    workflow = load(LATEST)
    steps = steps_of(workflow)
    tests = steps.index(step_running(workflow, "pytest"))
    check = steps.index(step_running(workflow, "diff"))
    assert check > tests
    condition = steps[check]["if"]
    assert "always()" in condition, (
        "a failed run needs to say whether the versions held"
    )
    assert "steps.install.outcome" in condition, (
        "it has nothing to compare without a snapshot"
    )
    assert step_running(workflow, "uv sync")["id"] == "install"


def run_step(
    script: str, directory: Path, *, freeze: str | None
) -> subprocess.CompletedProcess[str]:
    """Run one ``run:`` script with the shell that GitHub uses (``bash -e``) and a fake ``uv``."""
    bin_dir = directory / "bin"
    bin_dir.mkdir(exist_ok=True)
    (directory / "temp").mkdir(exist_ok=True)
    shim = bin_dir / "uv"
    shim.write_text(FAKE_UV, encoding="utf-8")
    shim.chmod(0o755)
    freeze_file = directory / "freeze.txt"
    freeze_file.unlink(missing_ok=True)
    if freeze is not None:
        freeze_file.write_text(freeze, encoding="utf-8")
    env = {
        **os.environ,
        "PATH": f"{bin_dir}{os.pathsep}{os.environ['PATH']}",
        "RUNNER_TEMP": str(directory / "temp"),
        "FAKE_FREEZE_FILE": str(freeze_file),
    }
    return subprocess.run(
        ["bash", "-e", "-c", script],
        cwd=directory,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )


@pytest.mark.skipif(shutil.which("bash") is None, reason="the steps are bash scripts")
class TestTheSelfCheck:
    """The install step writes a snapshot. The last step compares the environment with it."""

    INSTALLED = "ai-intervention-agent==1.9.2\ntomlkit==0.15.3\n"

    @pytest.fixture
    def snapshot_taken(self, tmp_path: Path) -> Path:
        install = step_running(load(LATEST), "uv sync")["run"]
        done = run_step(install, tmp_path, freeze=self.INSTALLED)
        assert done.returncode == 0, done.stderr
        return tmp_path

    def check(
        self, directory: Path, *, freeze: str | None
    ) -> subprocess.CompletedProcess[str]:
        return run_step(
            step_running(load(LATEST), "diff")["run"], directory, freeze=freeze
        )

    def test_passes_when_the_versions_stay_the_same(self, snapshot_taken: Path) -> None:
        done = self.check(snapshot_taken, freeze=self.INSTALLED)
        assert done.returncode == 0, done.stdout + done.stderr

    def test_fails_and_names_the_version_that_changed(
        self, snapshot_taken: Path
    ) -> None:
        done = self.check(
            snapshot_taken, freeze=self.INSTALLED.replace("0.15.3", "0.14.0")
        )
        assert done.returncode != 0
        assert "tomlkit==0.15.3" in done.stdout and "tomlkit==0.14.0" in done.stdout

    def test_fails_when_a_package_goes_missing(self, snapshot_taken: Path) -> None:
        done = self.check(snapshot_taken, freeze="ai-intervention-agent==1.9.2\n")
        assert done.returncode != 0

    def test_fails_when_uv_cannot_list_the_environment(
        self, snapshot_taken: Path
    ) -> None:
        done = self.check(snapshot_taken, freeze=None)
        assert done.returncode != 0


def test_covers_the_python_range_of_the_main_test_run_and_only_newer_ones() -> None:
    main = sorted(python_versions(load(TESTS)), key=version_key)
    mine = sorted(python_versions(load(LATEST)), key=version_key)
    assert mine[:2] == [main[0], main[-1]], (
        "the oldest and the newest of test.yml come first"
    )
    for version in mine[2:]:
        assert version_key(version) > version_key(main[-1]), (
            f"{version} lies inside the range that test.yml covers with the lock"
        )


def test_tests_the_python_that_the_job_name_says() -> None:
    job = only_job(load(LATEST))
    assert job["env"]["UV_PYTHON"] == "${{ matrix.python-version }}"
    assert "${{ matrix.python-version }}" in job["name"]
    setup = [
        step
        for step in job["steps"]
        if str(step.get("uses", "")).startswith("actions/setup-python@")
    ]
    assert [step["with"]["python-version"] for step in setup] == [
        "${{ matrix.python-version }}"
    ]


def test_every_action_is_pinned_to_a_commit_with_a_version_comment() -> None:
    uses = re.findall(
        r"^\s*(?:-\s+)?uses:\s*(.+)$", LATEST.read_text(encoding="utf-8"), re.M
    )
    assert uses
    for line in uses:
        assert re.fullmatch(r"[\w.-]+/[\w.-]+@[0-9a-f]{40} # v\d+\.\d+\.\d+", line), (
            line
        )


def test_the_token_can_only_read_and_checkout_leaves_no_credentials() -> None:
    workflow = load(LATEST)
    job = only_job(workflow)
    assert set(workflow["permissions"].values()) == {"read"}
    assert set(job.get("permissions", {}).values()) <= {"read"}
    checkouts = [
        step
        for step in job["steps"]
        if str(step.get("uses", "")).startswith("actions/checkout@")
    ]
    assert checkouts
    for step in checkouts:
        assert step["with"]["persist-credentials"] is False


def test_a_stuck_run_ends_within_the_time_of_the_main_test_run() -> None:
    limit = only_job(load(LATEST))["timeout-minutes"]
    assert isinstance(limit, int)
    assert 0 < limit <= only_job(load(TESTS))["timeout-minutes"]
