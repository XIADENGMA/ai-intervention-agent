"""Tests for the dependency audit CLI command shape and edge cases."""

from __future__ import annotations

import re
import subprocess
import tomllib
from pathlib import Path
from unittest import mock

import pytest

import scripts.dependency_audit as dependency_audit

TRIAGED_GHSA = "GHSA-rgw5-rvv9-x895"
UNRELATED_GHSA = "GHSA-aaaa-bbbb-cccc"


def advisory(name: str, ghsa: str) -> dict[str, str]:
    return {"name": name, "url": f"https://github.com/advisories/{ghsa}"}


def test_python_export_command_audits_all_nonlocal_locked_requirements() -> None:
    cmd = dependency_audit._python_requirements_export_cmd()

    assert cmd[:3] == ["uv", "export", "--format"]
    assert "--all-groups" in cmd
    assert "--all-extras" in cmd
    assert "--no-emit-project" in cmd
    assert "--no-hashes" in cmd


def test_pip_audit_command_uses_pinned_requirements_without_resolver(
    tmp_path: Path,
) -> None:
    requirements = tmp_path / "requirements.txt"
    cmd = dependency_audit._pip_audit_cmd(requirements)

    assert cmd[:2] == ["uvx", "pip-audit"]
    assert ["-r", str(requirements)] == cmd[2:4]
    assert "--format" in cmd
    assert "json" in cmd
    assert "--no-deps" in cmd
    assert "--disable-pip" in cmd


def test_python_audit_writes_exported_requirements_to_pip_audit_input() -> None:
    calls: list[list[str]] = []

    def fake_run_capture(cmd: list[str]) -> subprocess.CompletedProcess[str]:
        calls.append(cmd)
        if cmd == dependency_audit._python_requirements_export_cmd():
            return subprocess.CompletedProcess(cmd, 0, stdout="attrs==25.3.0\n")
        assert cmd[:2] == ["uvx", "pip-audit"]
        requirements = Path(cmd[3])
        assert requirements.read_text(encoding="utf-8") == "attrs==25.3.0\n"
        return subprocess.CompletedProcess(
            cmd,
            0,
            stdout='{"dependencies": [], "fixes": []}',
        )

    with mock.patch.object(
        dependency_audit, "_run_capture", side_effect=fake_run_capture
    ):
        ok, message = dependency_audit._run_python_audit()

    assert ok is True
    assert message == "pip-audit: no known vulnerabilities"
    assert calls[0] == dependency_audit._python_requirements_export_cmd()
    assert calls[1][0:2] == ["uvx", "pip-audit"]
    assert "--no-deps" in calls[1]
    assert "--disable-pip" in calls[1]


def test_python_audit_fails_when_pip_audit_reports_vulnerability() -> None:
    def fake_run_capture(cmd: list[str]) -> subprocess.CompletedProcess[str]:
        if cmd == dependency_audit._python_requirements_export_cmd():
            return subprocess.CompletedProcess(cmd, 0, stdout="flask==0.5\n")
        return subprocess.CompletedProcess(
            cmd,
            1,
            stdout='{"dependencies": [{"name": "flask", "vulns": [{"id": "x"}]}]}',
        )

    with mock.patch.object(
        dependency_audit, "_run_capture", side_effect=fake_run_capture
    ):
        ok, message = dependency_audit._run_python_audit()

    assert ok is False
    assert '"flask"' in message


def test_a_failed_export_is_not_reported_as_a_pip_audit_finding(
    capsys: pytest.CaptureFixture[str],
) -> None:
    def fake_run_capture(cmd: list[str]) -> subprocess.CompletedProcess[str]:
        assert cmd == dependency_audit._python_requirements_export_cmd()
        return subprocess.CompletedProcess(
            cmd, 1, stdout="", stderr="uv export: lock file is stale"
        )

    with (
        mock.patch.object(
            dependency_audit, "_run_capture", side_effect=fake_run_capture
        ),
        mock.patch.object(
            dependency_audit, "_run_python_floor_audit", return_value=(True, "clean")
        ),
        mock.patch.object(
            dependency_audit, "_run_npm_audit", return_value=(True, [], [])
        ),
    ):
        assert dependency_audit._main([]) == 1

    out = capsys.readouterr().out
    assert "uv export: lock file is stale" in out
    assert "the Python audit did not pass" in out
    assert "pip-audit reported" not in out


def test_floor_command_resolves_each_direct_dependency_at_its_lowest_version() -> None:
    cmd = dependency_audit._python_floor_requirements_cmd()

    assert cmd[:4] == ["uv", "pip", "compile", "pyproject.toml"]
    assert cmd[cmd.index("--resolution") + 1] == "lowest-direct"
    assert "--no-annotate" in cmd


def test_floor_audit_feeds_the_compiled_floors_to_pip_audit() -> None:
    calls: list[list[str]] = []

    def fake_run_capture(cmd: list[str]) -> subprocess.CompletedProcess[str]:
        calls.append(cmd)
        if cmd == dependency_audit._python_floor_requirements_cmd():
            return subprocess.CompletedProcess(cmd, 0, stdout="zeroconf==0.149.16\n")
        assert cmd[:2] == ["uvx", "pip-audit"]
        assert Path(cmd[3]).read_text(encoding="utf-8") == "zeroconf==0.149.16\n"
        return subprocess.CompletedProcess(
            cmd, 0, stdout='{"dependencies": [], "fixes": []}'
        )

    with mock.patch.object(
        dependency_audit, "_run_capture", side_effect=fake_run_capture
    ):
        ok, message = dependency_audit._run_python_floor_audit()

    assert ok is True
    assert message == "pip-audit: no known vulnerabilities at the declared floors"
    assert len(calls) == 2
    assert "--no-deps" in calls[1]
    assert "--disable-pip" in calls[1]


def test_floor_audit_fails_when_a_floor_admits_a_vulnerable_release() -> None:
    def fake_run_capture(cmd: list[str]) -> subprocess.CompletedProcess[str]:
        if cmd == dependency_audit._python_floor_requirements_cmd():
            return subprocess.CompletedProcess(cmd, 0, stdout="zeroconf==0.146.0\n")
        return subprocess.CompletedProcess(
            cmd,
            1,
            stdout='{"dependencies": [{"name": "zeroconf", "vulns": [{"id": "x"}]}]}',
        )

    with mock.patch.object(
        dependency_audit, "_run_capture", side_effect=fake_run_capture
    ):
        ok, message = dependency_audit._run_python_floor_audit()

    assert ok is False
    assert '"zeroconf"' in message


def test_a_failed_floor_resolution_stops_before_pip_audit() -> None:
    calls: list[list[str]] = []

    def fake_run_capture(cmd: list[str]) -> subprocess.CompletedProcess[str]:
        calls.append(cmd)
        return subprocess.CompletedProcess(
            cmd, 1, stdout="", stderr="No solution found"
        )

    with mock.patch.object(
        dependency_audit, "_run_capture", side_effect=fake_run_capture
    ):
        ok, message = dependency_audit._run_python_floor_audit()

    assert (ok, message) == (False, "No solution found")
    assert calls == [dependency_audit._python_floor_requirements_cmd()]


def test_a_vulnerable_floor_fails_the_gate_even_when_the_lock_is_clean(
    capsys: pytest.CaptureFixture[str],
) -> None:
    with (
        mock.patch.object(
            dependency_audit, "_run_python_audit", return_value=(True, "lock is clean")
        ),
        mock.patch.object(
            dependency_audit,
            "_run_python_floor_audit",
            return_value=(False, "zeroconf 0.146.0 has advisories"),
        ),
        mock.patch.object(
            dependency_audit, "_run_npm_audit", return_value=(True, [], [])
        ),
    ):
        assert dependency_audit._main([]) == 1

    out = capsys.readouterr().out
    assert "PASS: lock is clean" in out
    assert "the audit of the declared floors did not pass" in out
    assert "zeroconf 0.146.0 has advisories" in out


def test_the_gate_passes_when_the_lock_and_the_floors_are_clean(
    capsys: pytest.CaptureFixture[str],
) -> None:
    with (
        mock.patch.object(
            dependency_audit, "_run_python_audit", return_value=(True, "lock is clean")
        ),
        mock.patch.object(
            dependency_audit,
            "_run_python_floor_audit",
            return_value=(True, "floors are clean"),
        ),
        mock.patch.object(
            dependency_audit, "_run_npm_audit", return_value=(True, [], [])
        ),
    ):
        assert dependency_audit._main([]) == 0

    out = capsys.readouterr().out
    assert "PASS: lock is clean" in out
    assert "PASS: floors are clean" in out


PATCHED_FLOORS = {
    "fastmcp": (
        (4, 1, 2),
        ("GHSA-7xgj-8392-5q4r", "GHSA-vqqp-x5qm-5qp4"),
    ),
    "flask-cors": (
        (6, 0, 0),
        ("GHSA-43qf-4rqw-9q2g", "GHSA-8vgw-p6qm-5gr7", "GHSA-7rxf-gvfg-47g4"),
    ),
    "zeroconf": (
        (0, 149, 16),
        (
            "GHSA-9pgc-3ccv-5297",
            "GHSA-phvx-9mgw-67r5",
            "GHSA-rfg2-pjw2-56x2",
            "GHSA-9663-mqmp-p9mm",
            "GHSA-qc2x-6f54-m6h9",
        ),
    ),
}


def _declared_floors() -> dict[str, tuple[int, ...]]:
    pyproject = tomllib.loads(
        (dependency_audit.ROOT / "pyproject.toml").read_text(encoding="utf-8")
    )
    floors: dict[str, tuple[int, ...]] = {}
    for requirement in pyproject["project"]["dependencies"]:
        match = re.match(r"^([A-Za-z0-9_.-]+)\s*>=\s*([0-9][0-9.]*)", requirement)
        if match:
            floors[match.group(1).lower()] = tuple(
                int(part) for part in match.group(2).split(".")
            )
    return floors


@pytest.mark.parametrize("name", sorted(PATCHED_FLOORS))
def test_a_declared_floor_never_admits_a_version_with_a_known_advisory(
    name: str,
) -> None:
    first_patched, advisories = PATCHED_FLOORS[name]
    floor = _declared_floors()[name]

    assert floor >= first_patched, (
        f"{name}>={'.'.join(map(str, floor))} admits a release that "
        f"{', '.join(advisories)} affect"
    )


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
