"""五个发布版本来源的字符串必须一致且为合法 semver。

来源：``pyproject.toml``、``CITATION.cff``、根 ``package.json``、
``packages/vscode/package.json``、``package-lock.json`` 三处（与
``scripts/bump_version.py`` 写入一致）。``uv.lock`` 为生成文件，不在此锁内。

三层检查：文件存在且可解析；五处版本字符串相等；格式匹配
``^\\d+\\.\\d+\\.\\d+(-\\w+)?$``。v1.7.5 曾因 ``pyproject.toml``
与 ``package.json`` 不同步导致发布失败（见 release checklist B.1）。
"""

from __future__ import annotations

import json
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PYPROJECT_TOML = REPO_ROOT / "pyproject.toml"
CITATION_CFF = REPO_ROOT / "CITATION.cff"
PACKAGE_JSON = REPO_ROOT / "package.json"
VSCODE_PACKAGE_JSON = REPO_ROOT / "packages" / "vscode" / "package.json"
PACKAGE_LOCK_JSON = REPO_ROOT / "package-lock.json"

SEMVER_PATTERN = re.compile(r"^\d+\.\d+\.\d+(-[\w.]+)?$")


def _extract_pyproject_version() -> str:
    text = PYPROJECT_TOML.read_text(encoding="utf-8")
    m = re.search(r'(?m)^version\s*=\s*["\']([^"\']+)["\']', text)
    assert m is not None, f"cannot parse version from {PYPROJECT_TOML}"
    return m.group(1)


def _extract_citation_version() -> str:
    text = CITATION_CFF.read_text(encoding="utf-8")
    m = re.search(r'(?m)^version\s*:\s*["\']?([^"\'\n]+)["\']?\s*$', text)
    assert m is not None, f"cannot parse version from {CITATION_CFF}"
    return m.group(1).strip().strip('"').strip("'")


def _extract_package_json_version(path: Path) -> str:
    data = json.loads(path.read_text(encoding="utf-8"))
    v = data.get("version")
    assert isinstance(v, str), f"missing or non-string version in {path}"
    return v


def _extract_package_lock_versions() -> dict[str, str]:
    """package-lock.json 有 3 处 version: 顶层 + packages."" self-reference +
    packages."packages/vscode" 工作区条目 (``scripts/bump_version.py`` 同样写入并
    ``--check`` 这三处)。"""
    data = json.loads(PACKAGE_LOCK_JSON.read_text(encoding="utf-8"))
    out: dict[str, str] = {}
    if isinstance(data.get("version"), str):
        out["root"] = data["version"]
    packages = data.get("packages", {})
    packages_self = packages.get("", {})
    if isinstance(packages_self.get("version"), str):
        out["packages-self"] = packages_self["version"]
    packages_vscode = packages.get("packages/vscode", {})
    if isinstance(packages_vscode.get("version"), str):
        out["packages-vscode"] = packages_vscode["version"]
    return out


def _collect_all_versions() -> dict[str, str]:
    """收集所有版本号来源，返回 {source_label: version_string}。"""
    out: dict[str, str] = {}
    out["pyproject.toml"] = _extract_pyproject_version()
    out["CITATION.cff"] = _extract_citation_version()
    out["package.json"] = _extract_package_json_version(PACKAGE_JSON)
    out["packages/vscode/package.json"] = _extract_package_json_version(
        VSCODE_PACKAGE_JSON
    )
    lock_versions = _extract_package_lock_versions()
    for k, v in lock_versions.items():
        out[f"package-lock.json[{k}]"] = v
    return out


class TestLayer1AnchorFilesExist:
    """Layer 1: 所有版本来源文件存在 + 可解析。"""

    def test_pyproject_toml_exists(self):
        assert PYPROJECT_TOML.is_file(), f"layer 1: {PYPROJECT_TOML} missing"

    def test_citation_cff_exists(self):
        assert CITATION_CFF.is_file(), f"layer 1: {CITATION_CFF} missing"

    def test_package_json_exists(self):
        assert PACKAGE_JSON.is_file(), f"layer 1: {PACKAGE_JSON} missing"

    def test_vscode_package_json_exists(self):
        assert VSCODE_PACKAGE_JSON.is_file(), f"layer 1: {VSCODE_PACKAGE_JSON} missing"

    def test_package_lock_json_exists(self):
        assert PACKAGE_LOCK_JSON.is_file(), f"layer 1: {PACKAGE_LOCK_JSON} missing"

    def test_at_least_5_version_sources(self):
        versions = _collect_all_versions()
        assert len(versions) >= 5, (
            f"only {len(versions)} version source(s) found, "
            f"expected >= 5. Sources: {sorted(versions.keys())}"
        )

    def test_package_lock_carries_all_three_fields(self):
        """The lock holds the project's version three times (top level, the root
        package, the ``packages/vscode`` workspace); ``scripts/bump_version.py``
        writes and checks all three, so this invariant compares all three too."""
        labels = set(_collect_all_versions())
        expected = {
            "package-lock.json[root]",
            "package-lock.json[packages-self]",
            "package-lock.json[packages-vscode]",
        }
        assert expected <= labels, (
            f"package-lock.json fields missing from the comparison: "
            f"{sorted(expected - labels)}"
        )


class TestLayer2QuintetConsistency:
    """Layer 2: 所有版本号严格相等（字符串相等）。"""

    def test_all_versions_equal(self):
        versions = _collect_all_versions()
        unique_versions = set(versions.values())
        if len(unique_versions) != 1:
            details = "\n".join(
                f"  {src}: {ver!r}" for src, ver in sorted(versions.items())
            )
            raise AssertionError(
                f"version mismatch across {len(versions)} "
                f"sources ({len(unique_versions)} unique values):\n"
                f"{details}\n\n"
                f"Fix: ensure all sources have the same version string. "
                f"For release: bump using scripts/bump_version.py to "
                f"sync all sources atomically. v1.7.5 failed due to this "
                f"exact drift (pyproject.toml ahead of package.json)."
            )


class TestLayer3SemverFormat:
    """Layer 3: 版本号匹配 semver 格式。"""

    def test_all_versions_match_semver(self):
        versions = _collect_all_versions()
        violations: list[str] = []
        for src, ver in sorted(versions.items()):
            if not SEMVER_PATTERN.match(ver):
                violations.append(f"  {src}: {ver!r} not semver")
        assert not violations, (
            f"semver: {len(violations)} version source(s) don't match "
            f"semver pattern ^\\d+\\.\\d+\\.\\d+(-\\w+)?$:\n" + "\n".join(violations)
        )
