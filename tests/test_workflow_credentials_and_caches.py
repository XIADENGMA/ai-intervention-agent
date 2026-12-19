"""The workflows keep the checkout token out of ``.git`` and the release build off the cache.

``actions/checkout`` writes its token into ``.git/config``. Every later step can read it,
and an artifact that contains ``.git`` would carry it away. Only a job that runs
``git push`` needs the token, so every other checkout turns it off. The push job must keep
it, or the push fails.

``release.yml`` builds the files that get published. A cache entry that someone replaced
would put its content into them, so that workflow restores and saves no cache. The default
of ``astral-sh/setup-uv`` already skips the cache on a tag push. Writing ``enable-cache:
true`` switched that off.

One job of ``release.yml`` has no steps: ``ci`` calls ``test.yml``, which does use caches. That
is a gate. Its result is pass or fail, and none of the files that get published come from it.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest
import yaml

WORKFLOWS = Path(__file__).resolve().parent.parent / ".github" / "workflows"
RELEASE = WORKFLOWS / "release.yml"
WORKFLOW_FILES = sorted(WORKFLOWS.glob("*.yml"))


def load(path: Path) -> dict[Any, Any]:
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert isinstance(data, dict)
    return data


def uses(step: dict[str, Any], action: str) -> bool:
    return str(step.get("uses", "")).split("@")[0] == action


def runs_git_push(job: dict[str, Any]) -> bool:
    return any("git push" in step.get("run", "") for step in job.get("steps", []))


def checkouts(workflow: dict[Any, Any]) -> list[tuple[str, dict[str, Any], bool]]:
    """Each checkout step with its job name and whether that job pushes."""
    found = []
    for name, job in workflow["jobs"].items():
        pushes = runs_git_push(job)
        found.extend(
            (name, step, pushes)
            for step in job.get("steps", [])
            if uses(step, "actions/checkout")
        )
    return found


def release_steps(action: str) -> list[dict[str, Any]]:
    return [
        step
        for job in load(RELEASE)["jobs"].values()
        for step in job.get("steps", [])
        if uses(step, action)
    ]


@pytest.mark.parametrize("path", WORKFLOW_FILES, ids=lambda path: path.name)
def test_a_checkout_keeps_no_token_unless_its_job_pushes(path: Path) -> None:
    for job_name, step, pushes in checkouts(load(path)):
        kept = step.get("with", {}).get("persist-credentials") is not False
        if not pushes:
            assert not kept, (
                f"{path.name}, job {job_name}: this checkout leaves its token in "
                ".git/config, and nothing in the job pushes. Add "
                "`persist-credentials: false`."
            )


@pytest.mark.parametrize("path", WORKFLOW_FILES, ids=lambda path: path.name)
def test_the_job_that_pushes_keeps_the_token(path: Path) -> None:
    for job_name, step, pushes in checkouts(load(path)):
        if pushes:
            assert step.get("with", {}).get("persist-credentials") is not False, (
                f"{path.name}, job {job_name}: `git push` needs the token that "
                "checkout leaves in .git/config."
            )


def test_a_job_that_runs_git_push_is_seen() -> None:
    """With no pushing workflow left, the two tests above run on nothing. This one shows that they still would not."""
    workflow = {
        "jobs": {
            "pushes": {
                "steps": [
                    {"uses": "actions/checkout@v0"},
                    {"run": "git commit -m x\ngit push"},
                ]
            },
            "reads": {"steps": [{"uses": "actions/checkout@v0"}, {"run": "ls"}]},
        }
    }
    assert [(name, pushes) for name, _, pushes in checkouts(workflow)] == [
        ("pushes", True),
        ("reads", False),
    ]


def test_no_workflow_pushes() -> None:
    """`main` takes a commit only after the check `tools` has passed on it (docs/workflow.md).

    A push made with the token of a workflow run starts no workflow, so a commit that a
    workflow pushes can never carry that check. A workflow that pushes needs a decision first:
    where does it push, and who runs `tools` on the result? Then this list changes.
    """
    pushing = [
        path.name
        for path in WORKFLOW_FILES
        if any(pushes for _, _, pushes in checkouts(load(path)))
    ]
    assert pushing == []


def test_the_release_build_reads_and_writes_no_uv_cache() -> None:
    found = release_steps("astral-sh/setup-uv")
    assert found
    for step in found:
        assert step.get("with", {}).get("enable-cache") is False


def test_the_release_build_reads_and_writes_no_node_or_python_cache() -> None:
    found = release_steps("actions/setup-node") + release_steps("actions/setup-python")
    assert found
    for step in found:
        options = step.get("with", {})
        assert "cache" not in options
        assert "cache-dependency-path" not in options
    for step in release_steps("actions/setup-node"):
        # setup-node turns the npm cache on by itself once package.json names npm.
        assert step["with"].get("package-manager-cache") is False


def test_the_release_workflow_has_no_cache_step() -> None:
    assert release_steps("actions/cache") == []


def test_the_only_job_without_steps_is_the_call_of_the_test_workflow() -> None:
    without_steps = {
        name: job.get("uses")
        for name, job in load(RELEASE)["jobs"].items()
        if "steps" not in job
    }
    assert without_steps == {"ci": "./.github/workflows/test.yml"}
