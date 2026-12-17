"""CI 中 pytest-xdist 并行配置不变量。

锁 ``.github/workflows/test.yml`` 的 ``tools`` 作业与 ``Makefile`` 的 ``ci`` 配方里
pytest 命令为 ``-n 4 --dist=loadfile``，并保证 ``pytest-xdist>=3.6.0`` 在 pyproject
两个 dev 依赖段各声明一次。禁止 ``--dist=worksteal``（会把同文件测试拆到不同 worker，
污染共享 root logger 状态）。

``-n 4`` 相对串行约 3.8× 加速；``-n 8`` 在本机 SSE 集成场景反而更慢，
升 worker 数前需单独验证。

pytest 命令原先在 ``scripts/ci_gate.py`` 里赋值，该脚本已随 Python 产品一起移除。
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

import yaml

PROJECT_ROOT = Path(__file__).resolve().parent.parent
PYPROJECT = PROJECT_ROOT / "pyproject.toml"
TEST_WORKFLOW = PROJECT_ROOT / ".github" / "workflows" / "test.yml"
MAKEFILE = PROJECT_ROOT / "Makefile"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _load_pyproject() -> dict:
    return tomllib.loads(_read(PYPROJECT))


def _workflow_pytest_commands() -> list[str]:
    """``test.yml`` 里所有含 pytest 的 ``run`` 行（逐行，去掉续行前缀）。"""
    doc = yaml.safe_load(_read(TEST_WORKFLOW))
    lines: list[str] = []
    for job in doc["jobs"].values():
        for step in job["steps"]:
            for line in str(step.get("run", "")).splitlines():
                if "pytest" in line:
                    lines.append(line.strip())
    return lines


def _makefile_pytest_commands() -> list[str]:
    """``Makefile`` 配方里所有含 pytest 的命令行。"""
    return [
        line.strip()
        for line in _read(MAKEFILE).splitlines()
        if line.startswith("\t") and "pytest" in line
    ]


# pyproject.toml：pytest-xdist 双 group 声明
class TestPytestXdistDeclaredInBothGroups(unittest.TestCase):
    """pytest-xdist 必须同时在 optional-deps 和 dependency-groups 中声明"""

    def setUp(self) -> None:
        self.cfg = _load_pyproject()

    def test_pytest_xdist_in_optional_dependencies_dev(self) -> None:
        """``[project.optional-dependencies].dev`` 必须含 pytest-xdist。"""
        dev = self.cfg["project"]["optional-dependencies"]["dev"]
        match = [d for d in dev if d.startswith("pytest-xdist")]
        self.assertEqual(
            len(match),
            1,
            f"[project.optional-dependencies].dev 必须恰好声明 1 个 "
            f"pytest-xdist (找到 {len(match)}: {match})",
        )

    def test_pytest_xdist_in_dependency_groups_dev(self) -> None:
        """``[dependency-groups].dev`` 必须含 pytest-xdist。"""
        dev = self.cfg["dependency-groups"]["dev"]
        match = [d for d in dev if d.startswith("pytest-xdist")]
        self.assertEqual(
            len(match),
            1,
            f"[dependency-groups].dev 必须恰好声明 1 个 pytest-xdist "
            f"(找到 {len(match)}: {match})；否则 uv sync --all-groups "
            f"会在 optional-dependencies 与 dependency-groups 间漂移",
        )

    def test_pytest_xdist_version_floor_3_6(self) -> None:
        """pytest-xdist 声明须 ``>= 3.6.0``（subTest 与 loadfile 稳定）。"""
        dev_opt = self.cfg["project"]["optional-dependencies"]["dev"]
        dev_grp = self.cfg["dependency-groups"]["dev"]

        for spec in [dev_opt, dev_grp]:
            xdist = next((d for d in spec if d.startswith("pytest-xdist")), None)
            self.assertIsNotNone(xdist)
            assert xdist is not None
            m = re.search(r"pytest-xdist\s*>=\s*(\d+)\.(\d+)", xdist)
            self.assertIsNotNone(
                m,
                f"pytest-xdist 必须用 >=X.Y 语法声明 floor 版本 (找到 {xdist!r})",
            )
            assert m is not None
            major, minor = int(m.group(1)), int(m.group(2))
            self.assertTrue(
                (major, minor) >= (3, 6),
                f"pytest-xdist >= 3.6.0 (找到 {major}.{minor}), "
                f"低版本 worksteal/loadfile subTest 收集有 bug",
            )

    def test_pyproject_xdist_comment_matches_locked_dist_mode(self) -> None:
        """pyproject 里 pytest-xdist 旁注释须写 ``--dist=loadfile``，
        不得仍声称 CI 使用 worksteal。"""
        lines = _read(PYPROJECT).splitlines()
        # floor 会随依赖更新上移（Dependabot），这里只认声明行，不钉具体版本号。
        xdist_line = next(
            i
            for i, line in enumerate(lines)
            if re.search(r'"pytest-xdist>=\d+\.\d+(\.\d+)?"', line)
        )
        comment_block = "\n".join(lines[max(0, xdist_line - 8) : xdist_line])

        self.assertIn(
            "--dist=loadfile",
            comment_block,
            "pyproject 的 pytest-xdist 注释必须说明真实 CI 调度模式",
        )
        self.assertNotIn(
            "--dist=worksteal",
            comment_block,
            "pyproject 注释不得声称 CI 使用已拒绝的 worksteal",
        )


# test.yml 与 Makefile：pytest 命令
class TestCiPytestXdistConfig(unittest.TestCase):
    """``test.yml`` 的 ``tools`` 作业与 ``Makefile`` 的 ``ci`` 配方里的并行参数。"""

    def setUp(self) -> None:
        self.sources = {
            "test.yml": _workflow_pytest_commands(),
            "Makefile": [c for c in _makefile_pytest_commands() if "-n 4" in c],
        }

    def test_each_source_has_one_xdist_command(self) -> None:
        """两处各有一条带 ``-n`` 的 pytest 命令，解析不到就不算通过。"""
        for name, commands in self.sources.items():
            self.assertEqual(len(commands), 1, f"{name} 必须恰好一条 xdist pytest 命令")

    def test_pytest_cmd_contains_n_4(self) -> None:
        """pytest 命令必须含 ``-n 4`` (4 worker, sweet spot)。

        不允许 ``-n auto``（CI runner 通常 2 核，auto 反而比固定 4 慢）。
        """
        for name, commands in self.sources.items():
            for command in commands:
                self.assertRegex(command, r"(^|\s)-n 4(\s|$)", f"{name}: {command}")
                self.assertNotIn("-n auto", command, name)

    def test_pytest_cmd_contains_dist_loadfile(self) -> None:
        """pytest 命令必须含 ``--dist=loadfile``（同文件同 worker，
        避免 worksteal 污染共享 root logger）。"""
        for name, commands in self.sources.items():
            for command in commands:
                self.assertIn("--dist=loadfile", command, name)

    def test_pytest_cmd_does_not_contain_worksteal(self) -> None:
        """pytest 命令不得含 ``--dist=worksteal``。"""
        for name, commands in self.sources.items():
            for command in commands:
                self.assertNotIn(
                    "--dist=worksteal",
                    command,
                    f"{name} 禁止用 --dist=worksteal (会污染跨文件共享 fixture); "
                    "改用 --dist=loadfile",
                )

    def test_flags_come_in_the_locked_order(self) -> None:
        """``-n`` / ``4`` / ``--dist=loadfile`` 顺序锁定，两处写法一致。"""
        for name, commands in self.sources.items():
            for command in commands:
                self.assertIn("-n 4 --dist=loadfile", command, name)


# meta-lint：pytest 命令在两处写法一致
class TestCiPytestCmdSingleSourceOfTruth(unittest.TestCase):
    """``Makefile`` 的 ``ci`` 配方照抄 ``test.yml``，不得各写各的。"""

    def test_workflow_runs_pytest_exactly_once(self) -> None:
        """``test.yml`` 的 pytest 只跑一次，防多个调用点配置漂移。"""
        commands = _workflow_pytest_commands()
        self.assertEqual(
            len(commands), 1, f"test.yml 必须只跑 1 次 pytest (找到 {len(commands)} 处)"
        )

    def test_the_makefile_ci_recipe_runs_the_same_pytest(self) -> None:
        """``make ci`` 里的 pytest 参数与 ``test.yml`` 一字不差。"""
        (workflow,) = _workflow_pytest_commands()
        workflow_flags = re.sub(r"^uv run( --frozen)? ", "", workflow)
        flagged = [c for c in _makefile_pytest_commands() if "-n 4" in c]
        self.assertEqual(len(flagged), 1)
        makefile_flags = re.sub(r"^uv run( --frozen)? ", "", flagged[0])
        self.assertEqual(makefile_flags, workflow_flags)


if __name__ == "__main__":
    unittest.main()
