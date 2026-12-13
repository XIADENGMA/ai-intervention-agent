"""Tests for the dependency audit CLI command shape and edge cases."""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any
from unittest import mock

import pytest
import yaml

import scripts.dependency_audit as dependency_audit

TRIAGED_GHSA = "GHSA-rgw5-rvv9-x895"
UNRELATED_GHSA = "GHSA-aaaa-bbbb-cccc"


def advisory(name: str, ghsa: str) -> dict[str, str]:
    return {"name": name, "url": f"https://github.com/advisories/{ghsa}"}


def test_the_gate_passes_when_npm_is_clean(
    capsys: pytest.CaptureFixture[str],
) -> None:
    with mock.patch.object(
        dependency_audit, "_run_npm_audit", return_value=(True, [], [])
    ):
        assert dependency_audit._main(["--gate", "pr"]) == 0

    out = capsys.readouterr().out
    assert "gate=pr" in out
    assert "PASS: npm audit has no unaccepted findings" in out


def test_the_gate_fails_on_an_unaccepted_npm_finding(
    capsys: pytest.CaptureFixture[str],
) -> None:
    with mock.patch.object(
        dependency_audit,
        "_run_npm_audit",
        return_value=(False, [], ["left-pad (high)"]),
    ):
        assert dependency_audit._main([]) == 1

    out = capsys.readouterr().out
    assert "FAIL: npm audit has unaccepted findings (left-pad (high))" in out


def test_an_accepted_finding_is_a_warning_and_the_gate_passes(
    capsys: pytest.CaptureFixture[str],
) -> None:
    with mock.patch.object(
        dependency_audit,
        "_run_npm_audit",
        return_value=(True, ["brace-expansion (moderate)"], []),
    ):
        assert dependency_audit._main(["--gate", "release"]) == 0

    out = capsys.readouterr().out
    assert "WARN: accepted npm dev-tool findings (brace-expansion (moderate))" in out
    assert "dependency-audit.md" in out


@pytest.mark.parametrize("gate", ["local", "pr", "release"])
def test_every_gate_label_runs_the_same_checks(gate: str) -> None:
    with mock.patch.object(
        dependency_audit, "_run_npm_audit", return_value=(True, [], [])
    ) as audit:
        assert dependency_audit._main(["--gate", gate]) == 0

    audit.assert_called_once_with()


def test_an_unknown_gate_label_is_refused() -> None:
    with pytest.raises(SystemExit) as stop:
        dependency_audit._main(["--gate", "nightly"])

    assert stop.value.code == 2


def test_every_workflow_and_makefile_label_is_one_the_script_takes() -> None:
    root = Path(__file__).resolve().parents[1]
    texts = [
        *(root / ".github" / "workflows").glob("*.yml"),
        root / "Makefile",
    ]
    labels = {
        match
        for path in texts
        for match in re.findall(
            r"scripts/dependency_audit\.py --gate (\w+)",
            path.read_text(encoding="utf-8"),
        )
    }

    assert {"pr", "release", "local"} <= labels
    for label in labels:
        with mock.patch.object(
            dependency_audit, "_run_npm_audit", return_value=(True, [], [])
        ):
            assert dependency_audit._main(["--gate", label]) == 0


def test_the_run_says_that_cargo_audit_audits_the_rust_crates(
    capsys: pytest.CaptureFixture[str],
) -> None:
    # This script reads npm only. A pass must not read as a result for Cargo.lock.
    with mock.patch.object(
        dependency_audit, "_run_npm_audit", return_value=(True, [], [])
    ):
        assert dependency_audit._main([]) == 0

    out = capsys.readouterr().out
    assert "NOTE: Rust crates (Cargo.lock) are not audited by this script" in out
    assert "`cargo audit --no-yanked`" in out
    assert "`scripts/yanked_crates.py`" in out
    assert "`cargo-audit audit`" in out
    assert "``cargo audit``" in (dependency_audit.__doc__ or "")


def test_the_two_places_that_run_cargo_audit_are_the_ones_the_script_names() -> None:
    root = Path(dependency_audit.__file__).resolve().parents[1]
    makefile = (root / "Makefile").read_text(encoding="utf-8")
    recipe = makefile.split("\ndependency-audit:\n", 1)[1].split("\n\n", 1)[0]
    assert "cargo audit" in recipe
    workflow = (root / ".github" / "workflows" / "release.yml").read_text(
        encoding="utf-8"
    )
    assert "cargo-audit audit" in workflow
    assert (root / ".cargo" / "audit.toml").is_file()


def test_the_security_page_shows_the_note_that_the_script_prints_and_names_the_pin() -> (
    None
):
    root = Path(dependency_audit.__file__).resolve().parents[1]
    page = (root / "docs" / "security" / "dependency-audit.md").read_text(
        encoding="utf-8"
    )
    assert dependency_audit.RUST_AUDITED_ELSEWHERE_NOTE in page
    assert "cargo-audit is not set up" not in page
    assert "Nothing audits `Cargo.lock`" not in page
    workflow = (root / ".github" / "workflows" / "release.yml").read_text(
        encoding="utf-8"
    )
    pinned = re.search(r"^\s+tool: (cargo-audit@[\w.]+)\s*$", workflow, re.MULTILINE)
    assert pinned, "release.yml installs cargo-audit with a fixed version"
    assert f"`{pinned.group(1)}`" in page
    # The Rust section names every place that runs the tool.
    rust = page.split("## Rust crates", 1)[1].split("\n## ", 1)[0]
    for place in (
        "`make dependency-audit`",
        "`release.yml`",
        "`.github/workflows/rustsec-audit.yml`",
    ):
        assert place in rust, place
    assert "Three places run it:" in rust
    # The page says what starts the daily workflow: the two inputs of the audit and the workflow itself.
    assert (
        "changes `Cargo.lock`, `.cargo/audit.toml` or the workflow file itself, and on demand"
        in rust
    )
    # GitHub's documentation says that the scheduled workflows of a public repository are disabled after 60 days
    # without activity. It does not say what the other triggers do then, and the page must not claim it.
    assert "after 60 days with no activity" in rust
    assert "has to be enabled again by hand" in rust
    assert "does not say whether a push or a pull request" in rust
    assert "do not depend on that" not in rust


AUDIT_WORKFLOWS = ("release.yml", "rustsec-audit.yml")


def _workflow_text(name: str) -> str:
    root = Path(dependency_audit.__file__).resolve().parents[1]
    return (root / ".github" / "workflows" / name).read_text(encoding="utf-8")


@pytest.mark.parametrize("name", AUDIT_WORKFLOWS)
def test_the_audit_step_keeps_rustup_from_fetching_the_pinned_toolchain(
    name: str,
) -> None:
    # cargo-audit runs `cargo -V` in the working directory, to name the index directory of its yanked
    # check. Next to rust-toolchain.toml the rustup proxy installs the pinned toolchain for that call.
    # In a container that took 34 s against 14 s, and the toolchain was on disk afterwards. The variable
    # points the call at the stable toolchain that the runner image has.
    workflow = yaml.safe_load(_workflow_text(name))
    steps = [
        step
        for job in workflow["jobs"].values()
        for step in job.get("steps", [])
        if "cargo-audit audit" in step.get("run", "")
    ]
    assert len(steps) == 1
    assert steps[0].get("env", {}).get("RUSTUP_TOOLCHAIN") == "stable"


def _the_step_that_installs_cargo_audit(name: str) -> dict[str, Any]:
    workflow = yaml.safe_load(_workflow_text(name))
    steps = [
        step
        for job in workflow["jobs"].values()
        for step in job.get("steps", [])
        if str(step.get("with", {}).get("tool", "")).startswith("cargo-audit@")
    ]
    assert len(steps) == 1, name
    return steps[0]


def test_both_workflows_install_the_same_cargo_audit() -> None:
    # The daily workflow must not drift from the release gate: a newer tool in one of them would make the
    # same lock pass in one place and fail in the other.
    steps = {
        name: _the_step_that_installs_cargo_audit(name) for name in AUDIT_WORKFLOWS
    }
    assert len({step["with"]["tool"] for step in steps.values()}) == 1, steps
    assert len({step["uses"] for step in steps.values()}) == 1, steps


def test_the_audit_workflow_starts_every_day_and_when_the_lock_changes() -> None:
    # A lock that was clean yesterday can fail today (RUSTSEC-2026-0649 and RUSTSEC-2026-0650 for
    # serde_json 1.0.154, published on 2026-12-06), and no other workflow audits a pull request or the
    # branch between two releases.
    data = yaml.safe_load(_workflow_text("rustsec-audit.yml"))
    triggers = data.get("on", data.get(True))  # PyYAML reads the key `on` as True
    schedule = triggers["schedule"]
    assert len(schedule) == 1
    minute, hour, day_of_month, month, day_of_week = schedule[0]["cron"].split()
    # Once a day: a fixed minute and a fixed hour, on every day of every month. A star in the first two
    # fields would start it every minute or every hour, and nobody would read that many green runs.
    assert minute.isdigit()
    assert hour.isdigit()
    assert (day_of_month, month, day_of_week) == ("*", "*", "*")
    # The two files that decide the result, and the workflow itself, so that a change of the workflow
    # is run before it is merged. A fourth path would start the audit for changes that cannot alter it.
    watched = {"Cargo.lock", ".cargo/audit.toml", ".github/workflows/rustsec-audit.yml"}
    for event in ("pull_request", "push"):
        assert triggers[event]["branches"] == ["main"], event
        assert set(triggers[event]["paths"]) == watched, event
    assert "workflow_dispatch" in triggers


def test_the_audit_workflow_only_reads_the_repository_and_has_a_time_limit() -> None:
    # The job reads Cargo.lock and downloads a tool and a database. It writes nothing, so it asks for no
    # more than `contents: read`, and no job may replace that block with a wider one. A job that hangs
    # on a network call would hold a runner until GitHub stops it after six hours.
    data = yaml.safe_load(_workflow_text("rustsec-audit.yml"))
    assert data["permissions"] == {"contents": "read"}
    assert list(data["jobs"]) == ["audit"]
    job = data["jobs"]["audit"]
    assert "permissions" not in job
    limit = job["timeout-minutes"]
    assert isinstance(limit, int)
    assert 1 <= limit <= 30, limit


def test_the_clock_time_that_the_texts_name_is_the_time_of_the_cron() -> None:
    # The comment of the workflow and the notes on the CI jobs say when the audit starts. The test reads the
    # time from the cron line, so that a change of the cron fails until the texts say the new time.
    data = yaml.safe_load(_workflow_text("rustsec-audit.yml"))
    triggers = data.get("on", data.get(True))  # PyYAML reads the key `on` as True
    minute, hour = (int(field) for field in triggers["schedule"][0]["cron"].split()[:2])
    utc = f"{hour:02d}:{minute:02d} UTC"
    shanghai = f"{(hour + 8) % 24:02d}:{minute:02d} Asia/Shanghai"
    comment = _workflow_text("rustsec-audit.yml")
    assert f"每天 {utc} ≈ {shanghai}" in comment
    root = Path(dependency_audit.__file__).resolve().parents[1]
    notes = (root / "docs" / "rust-rewrite" / "cutover" / "ci.md").read_text(
        encoding="utf-8"
    )
    assert f"every day at {utc}" in notes


def test_the_gate_starts_no_python_audit() -> None:
    source = Path(dependency_audit.__file__).read_text(encoding="utf-8")
    code = source.split('"""', 2)[2]

    assert "pip-audit" not in code
    assert "uvx" not in code
    assert '"uv"' not in code


def test_accepted_npm_exception_still_requires_package_dry_run() -> None:
    finding = {
        "via": [advisory("brace-expansion", TRIAGED_GHSA)],
        "nodes": ["node_modules/brace-expansion"],
    }

    with mock.patch.object(
        dependency_audit,
        "_packaged_paths",
        return_value=["node_modules/brace-expansion/index.js"],
    ):
        assert dependency_audit._is_accepted_npm_finding("brace-expansion", finding)
        try:
            dependency_audit._assert_accepted_npm_not_packaged()
        except RuntimeError as exc:
            assert "no longer dev-only" in str(exc)
        else:
            raise AssertionError("packaged accepted npm exception must fail")


@pytest.mark.parametrize(
    ("name", "finding"),
    [
        (
            "@vscode/test-cli",
            {"via": ["mocha"], "nodes": ["node_modules/@vscode/test-cli"]},
        ),
        (
            "mocha",
            {
                "via": ["diff", "serialize-javascript"],
                "effects": ["@vscode/test-cli"],
                "nodes": ["node_modules/mocha"],
            },
        ),
        (
            "diff",
            {
                "effects": ["mocha"],
                "nodes": ["node_modules/mocha/node_modules/diff"],
            },
        ),
        (
            "serialize-javascript",
            {
                "effects": ["mocha"],
                "nodes": ["node_modules/mocha/node_modules/serialize-javascript"],
            },
        ),
    ],
)
def test_the_spent_test_runner_exceptions_no_longer_apply(
    name: str, finding: dict[str, object]
) -> None:
    assert not dependency_audit._is_accepted_npm_finding(name, finding)


@pytest.mark.parametrize(
    ("name", "finding", "accepted"),
    [
        (
            "brace-expansion",
            {"via": [advisory("brace-expansion", TRIAGED_GHSA)]},
            True,
        ),
        ("minimatch", {"via": ["brace-expansion"]}, True),
        (
            "brace-expansion",
            {"via": [advisory("brace-expansion", UNRELATED_GHSA)]},
            False,
        ),
        (
            "brace-expansion",
            {
                "via": [
                    advisory("brace-expansion", TRIAGED_GHSA),
                    advisory("brace-expansion", UNRELATED_GHSA),
                ]
            },
            False,
        ),
        ("minimatch", {"via": ["left-pad"]}, False),
        ("left-pad", {"via": ["brace-expansion"]}, False),
        ("minimatch", {"via": []}, False),
        (
            "left-pad",
            {"via": [advisory("left-pad", TRIAGED_GHSA)]},
            False,
        ),
    ],
)
def test_the_brace_expansion_exception_fails_closed(
    name: str, finding: dict[str, object], accepted: bool
) -> None:
    assert dependency_audit._is_accepted_npm_finding(name, finding) is accepted


def test_the_brace_expansion_exception_needs_its_triage_document(
    tmp_path: Path,
) -> None:
    finding = {"via": [advisory("brace-expansion", TRIAGED_GHSA)]}

    with mock.patch.object(
        dependency_audit,
        "NPM_TRIAGE_DOC_BRACE_EXPANSION",
        tmp_path / "missing.md",
    ):
        assert not dependency_audit._is_accepted_npm_finding("brace-expansion", finding)


def test_a_clean_npm_audit_passes_without_an_exception_or_a_dry_run() -> None:
    with (
        mock.patch.object(
            dependency_audit,
            "_load_json_stdout",
            return_value={"vulnerabilities": {}},
        ),
        mock.patch.object(
            dependency_audit,
            "_packaged_paths",
            side_effect=AssertionError("nothing is accepted, so no dry run"),
        ),
    ):
        assert dependency_audit._run_npm_audit() == (True, [], [])


ACCEPTED_AUDIT = {
    "vulnerabilities": {
        "brace-expansion": {
            "severity": "high",
            "via": [advisory("brace-expansion", TRIAGED_GHSA)],
            "nodes": ["node_modules/brace-expansion"],
        }
    }
}


def test_a_dev_dependency_in_the_package_is_caught_wherever_it_lives() -> None:
    with mock.patch.object(
        dependency_audit,
        "_packaged_paths",
        return_value=["node_modules/left-pad/index.js"],
    ):
        with pytest.raises(RuntimeError, match="no longer dev-only"):
            dependency_audit._assert_accepted_npm_not_packaged()


def test_a_package_without_dev_dependencies_passes_the_dry_run() -> None:
    with mock.patch.object(
        dependency_audit,
        "_packaged_paths",
        return_value=["package.json", "out/extension.js"],
    ):
        dependency_audit._assert_accepted_npm_not_packaged()


def test_an_accepted_npm_finding_is_reported_when_the_package_is_clean() -> None:
    with (
        mock.patch.object(
            dependency_audit, "_load_json_stdout", return_value=ACCEPTED_AUDIT
        ),
        mock.patch.object(
            dependency_audit, "_packaged_paths", return_value=["package.json"]
        ),
    ):
        assert dependency_audit._run_npm_audit() == (
            True,
            ["brace-expansion (high)"],
            [],
        )


def test_an_accepted_npm_finding_fails_when_the_package_ships_it() -> None:
    with (
        mock.patch.object(
            dependency_audit, "_load_json_stdout", return_value=ACCEPTED_AUDIT
        ),
        mock.patch.object(
            dependency_audit,
            "_packaged_paths",
            return_value=["node_modules/brace-expansion/index.js"],
        ),
    ):
        with pytest.raises(RuntimeError, match="no longer dev-only"):
            dependency_audit._run_npm_audit()
