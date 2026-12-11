"""CI verifies generated static assets without rewriting them."""

from __future__ import annotations

import re
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parents[1]
TEST_YML = REPO_ROOT / ".github" / "workflows" / "test.yml"
MAKEFILE = REPO_ROOT / "Makefile"
WORKFLOW_DOCS = (
    REPO_ROOT / "docs" / "workflow.md",
    REPO_ROOT / "docs" / "workflow.zh-CN.md",
)
STATIC_ASSET_SCRIPTS = ("minify_assets.py", "precompress_static.py")
STRIP_SYNC_SCRIPT = "sync_vscode_strip_markdown.py"


def _tools_job_lines() -> list[str]:
    workflow = yaml.safe_load(TEST_YML.read_text(encoding="utf-8"))
    lines: list[str] = []
    for step in workflow["jobs"]["tools"]["steps"]:
        lines.extend(str(step.get("run", "")).splitlines())
    return [line.strip() for line in lines]


def _calls(lines: list[str], script: str) -> list[str]:
    return [line for line in lines if f"scripts/{script}" in line]


def test_the_tools_job_uses_check_only_static_asset_commands() -> None:
    lines = _tools_job_lines()

    for script in STATIC_ASSET_SCRIPTS:
        calls = _calls(lines, script)
        assert len(calls) == 1, f"the tools job must run {script} once, got {calls}"
        assert calls[0].endswith(" --check"), (
            f"test.yml must validate {script} freshness without writes: {calls[0]}"
        )


def test_make_ci_uses_check_only_static_asset_commands() -> None:
    recipe = [
        line.strip()
        for line in MAKEFILE.read_text(encoding="utf-8").splitlines()
        if line.startswith("\t")
    ]
    for script in STATIC_ASSET_SCRIPTS:
        calls = _calls(recipe, script)
        assert calls, f"the Makefile does not run {script}"
        assert all(call.endswith(" --check") for call in calls), (
            f"a Makefile target writes the output of {script}: {calls}"
        )


def test_the_tools_job_checks_vscode_strip_markdown_freshness() -> None:
    calls = _calls(_tools_job_lines(), STRIP_SYNC_SCRIPT)
    assert len(calls) == 1, (
        f"the tools job must run {STRIP_SYNC_SCRIPT} once, got {calls}"
    )
    assert calls[0].endswith(" --check"), calls[0]


def test_make_ci_checks_vscode_strip_markdown_freshness() -> None:
    recipe = [
        line.strip()
        for line in MAKEFILE.read_text(encoding="utf-8").splitlines()
        if line.startswith("\t")
    ]
    calls = _calls(recipe, STRIP_SYNC_SCRIPT)
    assert calls, f"the Makefile does not run {STRIP_SYNC_SCRIPT}"
    assert all(call.endswith(" --check") for call in calls), calls


def test_workflow_docs_do_not_claim_ci_mode_writes_static_artifacts() -> None:
    forbidden = (".min`, `.gz`, `.br", ".min`、`.gz`、`.br")
    for path in WORKFLOW_DOCS:
        text = path.read_text(encoding="utf-8")
        for phrase in forbidden:
            assert phrase not in text, (
                f"{path.name} still says CI mode may write static artifacts; "
                "the tools job of test.yml is check-only for minify/precompress"
            )


def test_the_finder_tells_a_check_call_from_a_write_call() -> None:
    lines = [
        "uv run python scripts/minify_assets.py --check",
        "uv run python scripts/precompress_static.py",
    ]
    assert re.search(r"--check$", _calls(lines, "minify_assets.py")[0])
    assert not _calls(lines, "precompress_static.py")[0].endswith(" --check")
