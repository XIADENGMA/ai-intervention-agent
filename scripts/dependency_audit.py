#!/usr/bin/env python3
"""Reproducible Python + npm dependency security audit gate.

The command is intentionally small and boring:

* export locked third-party Python requirements with ``uv export``;
* audit the pinned requirements with ``uvx pip-audit`` without resolver work;
* resolve every direct dependency at its declared floor with ``uv pip compile``
  and audit that set the same way;
* run ``npm audit --audit-level=moderate --json`` against the root lockfile;
* allow only the documented brace-expansion dev-toolchain exception.

Anything else is a hard failure. The exception is tied to
``docs/security/dependency-audit.md`` and a package dry-run check so it
does not silently become a runtime/package exposure.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any, cast

ROOT = Path(__file__).resolve().parents[1]


NPM_TRIAGE_DOC_BRACE_EXPANSION = ROOT / "docs" / "security" / "dependency-audit.md"


BRACE_EXPANSION_REDOS_GHSAS = {
    "GHSA-3jxr-9vmj-r5cp",
    "GHSA-mh99-v99m-4gvg",
    "GHSA-rgw5-rvv9-x895",
}


BRACE_EXPANSION_DEV_CHAIN = {
    "brace-expansion",
    "minimatch",
    "glob",
    "mocha",
    "eslint",
    "@eslint/config-array",
    "@eslint/eslintrc",
}
FORBIDDEN_PACKAGED_TOKENS = (
    "node_modules/",
    "mocha",
    "brace-expansion",
)


def _python_requirements_export_cmd() -> list[str]:
    # ``--frozen`` reads ``uv.lock`` as committed. Without it, ``uv export`` locks again first:
    # the audit would cover a lock that nobody committed, and a PyPI mirror in the uv config
    # would rewrite the file.
    return [
        "uv",
        "export",
        "--format",
        "requirements-txt",
        "--all-groups",
        "--all-extras",
        "--no-emit-project",
        "--no-hashes",
        "--frozen",
    ]


def _python_floor_requirements_cmd() -> list[str]:
    # ``lowest-direct`` takes the declared floor of every direct dependency and the newest
    # release of everything else. A user who already holds an older release keeps it, because
    # pip does not upgrade a package that still satisfies the range. The floor is therefore
    # the oldest release the package can run with, and the lock never covers it.
    return [
        "uv",
        "pip",
        "compile",
        "pyproject.toml",
        "--resolution",
        "lowest-direct",
        "--no-header",
        "--no-annotate",
    ]


def _pip_audit_cmd(requirements: Path) -> list[str]:
    return [
        "uvx",
        "pip-audit",
        "-r",
        str(requirements),
        "--format",
        "json",
        "--no-deps",
        "--disable-pip",
    ]


def _run_capture(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        cmd,
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )


def _load_json_stdout(cmd: list[str], *, allowed_returncodes: set[int]) -> Any:
    completed = _run_capture(cmd)
    if completed.returncode not in allowed_returncodes:
        if completed.stdout:
            print(completed.stdout, file=sys.stderr)
        if completed.stderr:
            print(completed.stderr, file=sys.stderr)
        raise RuntimeError(
            f"{' '.join(cmd)} failed with exit code {completed.returncode}"
        )
    try:
        return json.loads(completed.stdout or "{}")
    except json.JSONDecodeError as exc:
        if completed.stdout:
            print(completed.stdout, file=sys.stderr)
        if completed.stderr:
            print(completed.stderr, file=sys.stderr)
        raise RuntimeError(
            f"{' '.join(cmd)} did not produce valid JSON: {exc}"
        ) from exc


def _via_names(finding: dict[str, Any]) -> set[str]:
    names: set[str] = set()
    for item in finding.get("via", []):
        if isinstance(item, str):
            names.add(item)
        elif isinstance(item, dict) and isinstance(item.get("name"), str):
            names.add(item["name"])
    return names


def _via_ghsa_ids(finding: dict[str, Any]) -> set[str]:
    """提取 finding.via 中 advisory 对象的 GHSA id（url 末段）。"""
    ghsas: set[str] = set()
    for item in finding.get("via", []):
        if isinstance(item, dict):
            url = item.get("url")
            if isinstance(url, str) and "/GHSA-" in url:
                ghsas.add(url.rsplit("/", 1)[-1])
    return ghsas


def _is_accepted_brace_expansion_family(name: str, finding: dict[str, Any]) -> bool:
    """brace-expansion 相关 dev 依赖链的文档化 npm audit 豁免。"""
    if name not in BRACE_EXPANSION_DEV_CHAIN:
        return False
    if not NPM_TRIAGE_DOC_BRACE_EXPANSION.exists():
        return False

    via_ghsas = _via_ghsa_ids(finding)
    if via_ghsas and not via_ghsas <= BRACE_EXPANSION_REDOS_GHSAS:
        return False

    via_names = _via_names(finding)
    if not via_names and not via_ghsas:
        return False
    return via_names <= BRACE_EXPANSION_DEV_CHAIN


def _is_accepted_npm_finding(name: str, finding: dict[str, Any]) -> bool:
    return _is_accepted_brace_expansion_family(name, finding)


def _pack_packages(data: Any) -> list[dict[str, Any]]:
    """``npm pack --dry-run --json`` 的 JSON 里的包对象。

    npm 11 打印包对象的列表；npm 12 带 ``--workspace`` 时打印以 workspace 名为键的对象
    （``{"ai-intervention-agent": {...}}``）；没有 ``--workspace`` 的写法可能直接给一个包对象。
    三种都认，别的形状报错。
    """
    if isinstance(data, list):
        return [item for item in data if isinstance(item, dict)]
    if isinstance(data, dict):
        if isinstance(data.get("files"), list):
            return [data]
        return [item for item in data.values() if isinstance(item, dict)]
    raise RuntimeError(
        "npm pack --dry-run --json returned JSON that is neither a list nor an object: "
        f"{type(data).__name__}"
    )


def _packaged_paths() -> list[str]:
    data = _load_json_stdout(
        ["npm", "pack", "--workspace", "ai-intervention-agent", "--dry-run", "--json"],
        allowed_returncodes={0},
    )
    paths: list[str] = []
    for package in _pack_packages(data):
        files = package.get("files")
        if not isinstance(files, list):
            continue
        for file_entry in files:
            if isinstance(file_entry, dict) and isinstance(file_entry.get("path"), str):
                paths.append(file_entry["path"])
    if not paths:
        # 一份没有任何文件的清单什么也证明不了：空列表会让“没有 node_modules 路径”的检查白白通过。
        raise RuntimeError(
            "npm pack --dry-run --json listed no files, so it cannot show that the "
            "package holds no dev-only paths"
        )
    return paths


def _assert_accepted_npm_not_packaged() -> None:
    paths = _packaged_paths()
    leaked = [
        path for path in paths for token in FORBIDDEN_PACKAGED_TOKENS if token in path
    ]
    if leaked:
        sample = "\n  ".join(sorted(set(leaked))[:20])
        raise RuntimeError(
            "accepted npm audit exception is no longer dev-only; package dry-run "
            f"contains forbidden paths:\n  {sample}"
        )


def _audit_python_requirements(
    requirements_cmd: list[str], clean_message: str
) -> tuple[bool, str]:
    with tempfile.TemporaryDirectory(prefix="aiia-pip-audit-") as tmp:
        requirements = Path(tmp) / "requirements.txt"
        produced = _run_capture(requirements_cmd)
        if produced.returncode != 0:
            return False, produced.stderr or produced.stdout
        requirements.write_text(produced.stdout, encoding="utf-8")

        audit = _run_capture(_pip_audit_cmd(requirements))
        if audit.returncode == 0:
            return True, clean_message
        return False, audit.stdout or audit.stderr


def _run_python_audit() -> tuple[bool, str]:
    return _audit_python_requirements(
        _python_requirements_export_cmd(), "pip-audit: no known vulnerabilities"
    )


def _run_python_floor_audit() -> tuple[bool, str]:
    return _audit_python_requirements(
        _python_floor_requirements_cmd(),
        "pip-audit: no known vulnerabilities at the declared floors",
    )


def _run_npm_audit() -> tuple[bool, list[str], list[str]]:
    data = _load_json_stdout(
        ["npm", "audit", "--audit-level=moderate", "--json"],
        allowed_returncodes={0, 1},
    )
    if not isinstance(data, dict):
        raise RuntimeError("npm audit JSON root must be an object")
    vulnerabilities_obj = data.get("vulnerabilities", {})
    if not isinstance(vulnerabilities_obj, dict):
        raise RuntimeError("npm audit JSON missing vulnerabilities object")
    vulnerabilities = cast("dict[str, Any]", vulnerabilities_obj)

    accepted: list[str] = []
    unaccepted: list[str] = []
    for raw_name, raw_finding in sorted(vulnerabilities.items()):
        name = str(raw_name)
        if not isinstance(raw_finding, dict):
            unaccepted.append(f"{name}: malformed finding")
            continue
        finding = cast("dict[str, Any]", raw_finding)
        severity = str(finding.get("severity", "unknown"))
        if _is_accepted_npm_finding(name, finding):
            accepted.append(f"{name} ({severity})")
        else:
            unaccepted.append(f"{name} ({severity})")

    if accepted:
        _assert_accepted_npm_not_packaged()

    return not unaccepted, accepted, unaccepted


def _main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Run reproducible Python and npm dependency security audits."
    )
    parser.add_argument(
        "--gate",
        choices=("local", "pr", "release"),
        default="local",
        help=(
            "Gate label for reporting. All modes fail on Python vulnerabilities "
            "and unaccepted npm findings; accepted npm dev-tool findings remain "
            "visible warnings."
        ),
    )
    args = parser.parse_args(argv)

    ok = True
    print(f"[dependency-audit] gate={args.gate}")

    python_ok, python_message = _run_python_audit()
    if python_ok:
        print(f"[dependency-audit] PASS: {python_message}")
    else:
        ok = False
        print(
            "[dependency-audit] FAIL: the Python audit did not pass "
            "(the output of the failing step follows)"
        )
        print(python_message)

    floors_ok, floors_message = _run_python_floor_audit()
    if floors_ok:
        print(f"[dependency-audit] PASS: {floors_message}")
    else:
        ok = False
        print(
            "[dependency-audit] FAIL: the audit of the declared floors did not pass "
            "(the output of the failing step follows)"
        )
        print(floors_message)

    npm_ok, accepted, unaccepted = _run_npm_audit()
    if accepted:
        print(
            "[dependency-audit] WARN: accepted npm dev-tool findings "
            f"({', '.join(accepted)})"
        )
        print(
            "[dependency-audit] WARN: exception document: "
            f"{NPM_TRIAGE_DOC_BRACE_EXPANSION}"
        )
    if npm_ok:
        print("[dependency-audit] PASS: npm audit has no unaccepted findings")
    else:
        ok = False
        print(
            "[dependency-audit] FAIL: npm audit has unaccepted findings "
            f"({', '.join(unaccepted)})"
        )

    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(_main(sys.argv[1:]))
