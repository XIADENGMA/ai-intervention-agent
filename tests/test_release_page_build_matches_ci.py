"""``release.yml`` builds the page the way ``test.yml`` does, but reads and writes no cache.

The binary embeds the page, so the wheels that ship carry whatever the page build produced. The
release builds it again instead of taking the artifact of ``test.yml``: that job restores a cache
of build products, and a cache entry that someone replaced would reach the published files. The
steps are the same text in both files, and this file keeps it that way. If a step changes in one
file (a new binaryen version, a new check), the other file has to follow.

``release.yml`` also calls ``test.yml`` for the whole gate. Both files upload artifacts into the
same run, and a name that two uploads share fails the second upload.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import yaml

WORKFLOWS = Path(__file__).resolve().parent.parent / ".github" / "workflows"
CACHE_ACTIONS = ("Swatinem/rust-cache", "actions/cache")


def load(name: str) -> dict[Any, Any]:
    data = yaml.safe_load((WORKFLOWS / name).read_text(encoding="utf-8"))
    assert isinstance(data, dict)
    return data


def action(step: dict[str, Any]) -> str:
    return str(step.get("uses", "")).split("@")[0]


def steps(workflow: str, job: str) -> list[dict[str, Any]]:
    return load(workflow)["jobs"][job]["steps"]


def uploads(workflow: str) -> list[str]:
    return [
        step["with"]["name"]
        for job in load(workflow)["jobs"].values()
        for step in job.get("steps", [])
        if action(step) == "actions/upload-artifact"
    ]


def test_the_release_page_build_reads_and_writes_no_cache() -> None:
    for step in steps("release.yml", "ui"):
        assert action(step) not in CACHE_ACTIONS


def test_ci_does_use_the_cache_so_that_the_difference_is_real() -> None:
    assert any(
        action(step) == "Swatinem/rust-cache" for step in steps("test.yml", "ui")
    )


def test_every_other_step_of_the_page_build_is_the_same_text_in_both_files() -> None:
    ci = [s for s in steps("test.yml", "ui") if action(s) not in CACHE_ACTIONS]
    release = steps("release.yml", "ui")
    assert len(ci) == len(release), (
        "the two page builds have a different number of steps"
    )
    for left, right in zip(ci, release, strict=True):
        if action(left) == "actions/upload-artifact":
            # The same step, but for the name of the artifact and the name of the step: see
            # the tests below.
            left = {
                **left,
                "name": right["name"],
                "with": {**left["with"], "name": right["with"]["name"]},
            }
        assert left == right, (
            f"step {left.get('name')!r} differs between test.yml and release.yml"
        )


def test_the_release_calls_test_yml_and_test_yml_can_be_called() -> None:
    release = load("release.yml")["jobs"]["ci"]
    assert release["uses"] == "./.github/workflows/test.yml"
    triggers = load("test.yml").get("on", load("test.yml").get(True))
    assert "workflow_call" in triggers


def test_no_artifact_name_is_uploaded_by_both_files() -> None:
    shared = set(uploads("test.yml")) & set(uploads("release.yml"))
    assert shared == set(), f"two uploads in one run share a name: {sorted(shared)}"


def test_the_wheels_take_the_page_of_the_release_build_and_not_the_one_of_ci() -> None:
    names = [
        step["with"]["name"]
        for step in steps("release.yml", "wheels")
        if action(step) == "actions/download-artifact" and "pattern" not in step["with"]
    ]
    assert names == ["release-page"]
    assert "release-page" in uploads("release.yml")
