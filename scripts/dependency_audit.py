#!/usr/bin/env python3
"""Reproducible npm dependency security audit gate.

The product is a Rust workspace, and the Python half of this gate is gone: it exported the
locked Python requirements and audited them and their declared floors with ``pip-audit``.
Those were the runtime dependencies of the Python package, which the Rust binary replaces.
The Python tools (ruff, ty, pytest) are development tools of this repository and ship to
nobody.

What the gate does now is small:

* run ``npm audit --audit-level=moderate --json`` against the root lockfile;
* allow only the documented brace-expansion dev-toolchain exception;
* for that exception, check with ``npm pack --dry-run`` that the VS Code extension package
  holds no dev-only path.

Anything else is a hard failure. The exception is tied to
``docs/security/dependency-audit.md`` and a package dry-run check so it does not silently
become a runtime/package exposure.

Rust crates are NOT audited here. ``cargo audit`` is not installed on the machine that
rewrote this script, and no workflow installs it, so the gate says nothing about
``Cargo.lock`` and prints a note in every run so that nobody reads a pass as a Rust result.
To close the gap, install ``cargo-audit`` (``cargo install cargo-audit --locked``) and run
``cargo audit`` in the repository root, or add a RustSec audit step to ``test.yml``. Then
add that command to this script, and delete this paragraph and ``RUST_NOT_AUDITED_NOTE``.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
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

RUST_NOT_AUDITED_NOTE = (
    "Rust crates (Cargo.lock) are not audited: cargo-audit is not set up. "
    "A pass here says nothing about them. See the docstring of scripts/dependency_audit.py."
)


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
        description="Run the reproducible npm dependency security audit."
    )
    parser.add_argument(
        "--gate",
        choices=("local", "pr", "release"),
        default="local",
        help=(
            "Gate label for reporting. All modes fail on unaccepted npm findings; "
            "accepted npm dev-tool findings remain visible warnings. "
            "Rust crates are not audited in any mode."
        ),
    )
    args = parser.parse_args(argv)

    ok = True
    print(f"[dependency-audit] gate={args.gate}")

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

    print(f"[dependency-audit] NOTE: {RUST_NOT_AUDITED_NOTE}")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(_main(sys.argv[1:]))
