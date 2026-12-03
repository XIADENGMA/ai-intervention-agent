"""The Tests workflow runs the pytest suite once and measures no coverage.

The old matrix ran ``ci_gate.py`` on five Python versions and added ``--with-coverage`` to the
3.11 cell only. The suite took 27 minutes there, so a second run of it on another job would
double the wait. The new ``tools`` job runs pytest once. Coverage left with ``run_coverage.sh``:
no step measures it and no step uploads a ``coverage.xml``.

The one artifact of the workflow is the page build. The binary embeds ``assets/wasm`` while it
compiles, and that folder is not in git, so the ``ui`` job uploads it and the ``contract`` job
takes it back before its first ``cargo`` run. Without that, ``GET /`` answers 503 on a clean
runner and every golden of the page fails.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import yaml

ROOT = Path(__file__).resolve().parents[1]
TEST_WORKFLOW = ROOT / ".github" / "workflows" / "test.yml"
PAGE_BUILD = "page-build"
PAGE_FOLDER = "crates/ai-intervention-agent/assets/wasm"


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
            if str(step.get("uses", "")).startswith("actions/upload-artifact@"):
                assert step.get("with", {}).get("name") == PAGE_BUILD, (
                    f"{name}: a step uploads an artifact other than the page build"
                )


def _steps_that(job: str, prefix: str) -> list[dict[str, Any]]:
    return [
        step
        for step in _jobs()[job]["steps"]
        if str(step.get("uses", "")).startswith(prefix)
    ]


def test_the_contract_job_takes_the_page_build_from_the_ui_job() -> None:
    jobs = _jobs()
    needs = jobs["contract"].get("needs")
    assert needs in ("ui", ["ui"]), "contract must wait for ui, which builds the page"

    uploads = _steps_that("ui", "actions/upload-artifact@")
    downloads = _steps_that("contract", "actions/download-artifact@")
    assert [step["with"]["name"] for step in uploads] == [PAGE_BUILD]
    assert [step["with"]["name"] for step in downloads] == [PAGE_BUILD]
    assert uploads[0]["with"]["path"] == PAGE_FOLDER
    assert downloads[0]["with"]["path"] == PAGE_FOLDER

    steps = jobs["contract"]["steps"]
    first_cargo = next(
        i for i, step in enumerate(steps) if "cargo" in str(step.get("run", ""))
    )
    assert steps.index(downloads[0]) < first_cargo, (
        "the page build must be in place before the first cargo run of the contract job"
    )
