"""The Tests workflow runs the pytest suite once and measures no coverage.

The old matrix ran ``ci_gate.py`` on five Python versions and added ``--with-coverage`` to the
3.11 cell only. The suite took 27 minutes there, so a second run of it on another job would
double the wait. The new ``tools`` job runs pytest once. Coverage left with ``run_coverage.sh``:
no step measures it and no step uploads a ``coverage.xml``.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import yaml

ROOT = Path(__file__).resolve().parents[1]
TEST_WORKFLOW = ROOT / ".github" / "workflows" / "test.yml"


def _jobs() -> dict[str, dict[str, Any]]:
    doc = yaml.safe_load(TEST_WORKFLOW.read_text(encoding="utf-8"))
    assert isinstance(doc, dict)
    return dict(doc["jobs"])


def _pytest_steps() -> list[tuple[str, dict[str, Any]]]:
    return [
        (name, step)
        for name, job in _jobs().items()
        for step in job["steps"]
        if "pytest" in str(step.get("run", ""))
    ]


def test_pytest_runs_once_and_in_the_tools_job() -> None:
    found = _pytest_steps()

    assert [name for name, _ in found] == ["tools"], (
        "test.yml should run the pytest suite exactly once, in the tools job"
    )
    run = str(found[0][1]["run"])
    assert "-n 4 --dist=loadfile" in run
    assert "if" not in found[0][1]


def test_no_step_measures_or_uploads_coverage() -> None:
    for name, job in _jobs().items():
        for step in job["steps"]:
            text = (
                f"{step.get('run', '')} {step.get('uses', '')} {step.get('with', '')}"
            )
            assert "--cov" not in text, f"{name}: a step measures coverage"
            assert "coverage.xml" not in text, f"{name}: a step handles coverage.xml"
            assert not str(step.get("uses", "")).startswith(
                "actions/upload-artifact@"
            ), f"{name}: a step uploads an artifact; coverage was the only one"
