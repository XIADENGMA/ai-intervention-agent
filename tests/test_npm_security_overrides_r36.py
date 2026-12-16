"""根 ``package.json`` 须保留安全相关的 ``overrides``（flatted、serialize-javascript、diff、glob、minimatch、semver）。

传递依赖版本低于补丁时由 overrides 拉高；详情见 ``docs/security/dependency-audit.md``。
静态检查这些条目，不跑 ``npm audit``（CI 可能无网或无 npm）。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
ROOT_PACKAGE_JSON = REPO_ROOT / "package.json"
ROOT_LOCKFILE = REPO_ROOT / "package-lock.json"

REQUIRED_OVERRIDES: dict[str, str] = {
    "flatted": "^3.4.2",
    "serialize-javascript": "^7.0.5",
    "diff": "^8.0.3",
    "glob": "^14.0.6",
    "minimatch": "^11.0.8",
    "semver": "^7.8.6",
}

_SEMVER_RE = re.compile(
    r"^\^(?P<major>\d+)\.(?P<minor>\d+)\.(?P<patch>\d+)(?:-[\w.+-]+)?$"
)


def _load_root_pkg() -> dict:
    return json.loads(ROOT_PACKAGE_JSON.read_text(encoding="utf-8"))


def _parse_caret_min(spec: str) -> tuple[int, int, int]:
    m = _SEMVER_RE.match(spec)
    if not m:
        raise ValueError(f"unsupported semver spec: {spec!r}")
    return int(m.group("major")), int(m.group("minor")), int(m.group("patch"))


def _parse_locked_version(version: str) -> tuple[int, int, int]:
    return _parse_caret_min(f"^{version}")


class TestNpmSecurityOverrides(unittest.TestCase):
    def test_root_package_has_overrides_block(self) -> None:
        """根 ``package.json`` 必须存在 ``overrides`` 字段。"""
        pkg = _load_root_pkg()
        self.assertIn(
            "overrides",
            pkg,
            "package.json 缺少 overrides 字段；会回退到带漏洞的依赖版本",
        )
        self.assertIsInstance(
            pkg["overrides"],
            dict,
            "package.json overrides 必须是 object",
        )

    def test_each_required_override_present(self) -> None:
        """每个登记的 override 缺一不可，且 caret 下限必须 ≥ patched 版本。"""
        pkg = _load_root_pkg()
        overrides = pkg.get("overrides", {})
        for name, expected_caret in REQUIRED_OVERRIDES.items():
            with self.subTest(package=name):
                self.assertIn(
                    name,
                    overrides,
                    (
                        f"package.json overrides 缺少 {name!r}；"
                        f"必须 pin 至 {expected_caret}（含安全补丁）"
                    ),
                )
                actual_spec = overrides[name]
                self.assertIsInstance(actual_spec, str)
                actual = _parse_caret_min(actual_spec)
                expected = _parse_caret_min(expected_caret)
                self.assertGreaterEqual(
                    actual,
                    expected,
                    (
                        f"package.json overrides[{name!r}] = {actual_spec}，"
                        f"低于要求的 {expected_caret}（含安全补丁）"
                    ),
                )

    def test_overrides_only_contain_security_pins(self) -> None:
        """防止 overrides 被滥用为 ad-hoc 版本管理槽。

        当前策略：只把 overrides 用于安全漏洞补丁。如果未来加入功能性
        override，应当在本测试 ``REQUIRED_OVERRIDES`` 同步登记，并且在
        commit message 里说明原因。
        """
        pkg = _load_root_pkg()
        overrides = pkg.get("overrides", {})
        unexpected = set(overrides) - set(REQUIRED_OVERRIDES)
        self.assertFalse(
            unexpected,
            (
                f"package.json overrides 出现未登记 key: {sorted(unexpected)}；"
                "若是新的安全补丁，请同时更新 tests/test_npm_security_overrides_r36.py 的 "
                "REQUIRED_OVERRIDES，方便审计追踪"
            ),
        )

    def test_every_locked_copy_meets_its_override_floor(self) -> None:
        """An override floor that the lockfile does not meet only looks patched."""
        packages = json.loads(ROOT_LOCKFILE.read_text(encoding="utf-8"))["packages"]
        for name, spec in _load_root_pkg()["overrides"].items():
            floor = _parse_caret_min(spec)
            copies = {
                path: entry["version"]
                for path, entry in packages.items()
                if path.rsplit("node_modules/", 1)[-1] == name
            }
            with self.subTest(package=name):
                self.assertTrue(copies, f"package-lock.json has no copy of {name!r}")
                for path, version in copies.items():
                    self.assertGreaterEqual(
                        _parse_locked_version(version),
                        floor,
                        f"{path} is locked at {version}, below the override {spec}",
                    )

    def test_root_package_overrides_does_not_silently_drop_workspace(self) -> None:
        """``overrides`` 是 npm 顶层独有特性，加入 overrides 不应误删 workspaces。"""
        pkg = _load_root_pkg()
        self.assertIn(
            "workspaces",
            pkg,
            "root package.json 必须保留 workspaces 字段",
        )
        self.assertIn(
            "packages/vscode",
            pkg["workspaces"],
            "workspaces 必须包含 packages/vscode",
        )


if __name__ == "__main__":
    unittest.main()
