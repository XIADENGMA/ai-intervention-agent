"""CI gate 中 pytest-xdist 并行配置不变量。

锁 ``scripts/ci_gate.py`` 里 ``pytest_cmd`` 为 ``-n 4 --dist=loadfile``，
并保证 ``pytest-xdist>=3.6.0`` 在 pyproject 两个 dev 依赖段各声明一次。
禁止 ``--dist=worksteal``（会把同文件测试拆到不同 worker，污染共享
root logger 状态）。

``-n 4`` 相对串行约 3.8× 加速；``-n 8`` 在本机 SSE 集成场景反而更慢，
升 worker 数前需单独验证。
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
PYPROJECT = PROJECT_ROOT / "pyproject.toml"
CI_GATE = PROJECT_ROOT / "scripts" / "ci_gate.py"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _load_pyproject() -> dict:
    return tomllib.loads(_read(PYPROJECT))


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
        xdist_line = next(
            i for i, line in enumerate(lines) if '"pytest-xdist>=3.6.0"' in line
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


# scripts/ci_gate.py：pytest_cmd
class TestCiGatePytestXdistConfig(unittest.TestCase):
    """``ci_gate.py`` 的 ``pytest_cmd`` 并行参数。"""

    def setUp(self) -> None:
        self.src = _read(CI_GATE)

    def test_pytest_cmd_contains_n_4(self) -> None:
        """``pytest_cmd`` 必须含 ``-n 4`` (4 worker, sweet spot)。

        不允许 ``-n auto``（CI runner 通常 2 核，auto 反而比固定 4 慢）。
        """
        m = re.search(
            r"pytest_cmd\s*=\s*\[[^\]]*?\"-n\"[^\]]*?\"4\"[^\]]*?\]",
            self.src,
            re.DOTALL,
        )
        self.assertIsNotNone(
            m,
            'ci_gate.py pytest_cmd 必须含 [..., "-n", "4", ...] '
            "(4 worker 是 sweet spot, 不允许 -n auto)",
        )

    def test_pytest_cmd_contains_dist_loadfile(self) -> None:
        """``pytest_cmd`` 必须含 ``--dist=loadfile``（同文件同 worker，
        避免 worksteal 污染共享 root logger）。"""
        m = re.search(
            r"pytest_cmd\s*=\s*\[[^\]]*?\"--dist=loadfile\"[^\]]*?\]",
            self.src,
            re.DOTALL,
        )
        self.assertIsNotNone(
            m,
            'ci_gate.py pytest_cmd 必须含 "--dist=loadfile" '
            "(不允许 worksteal，后者会把同文件拆到不同 worker 并污染共享状态)",
        )

    def test_pytest_cmd_does_not_contain_worksteal(self) -> None:
        """``pytest_cmd`` 不得含 ``--dist=worksteal``。"""
        self.assertNotIn(
            "--dist=worksteal",
            self.src,
            "ci_gate.py 禁止用 --dist=worksteal (会污染跨文件共享 fixture); "
            "改用 --dist=loadfile",
        )

    def test_r305_xdist_config_present_in_ci_gate(self) -> None:
        """``ci_gate.py`` 源码须含 ``"--dist=loadfile"``。"""
        self.assertIn('"--dist=loadfile"', self.src)

    def test_r305_loadfile_rationale_documented(self) -> None:
        """``pytest_cmd`` 中 ``-n`` / ``4`` / ``--dist=loadfile`` 顺序锁定。"""
        m = re.search(
            r'"-n",\s*\n?\s*"4",\s*\n?\s*"--dist=loadfile"',
            self.src,
        )
        self.assertIsNotNone(
            m,
            "ci_gate.py 注释须说明为何选用 loadfile 而非 worksteal "
            "(避免跨 worker 污染共享 root logger 等状态)",
        )


# meta-lint：pytest_cmd 唯一定义点
class TestCiGatePytestCmdSingleSourceOfTruth(unittest.TestCase):
    """``pytest_cmd`` 在 ``ci_gate.py`` 中只可赋值一次。"""

    def setUp(self) -> None:
        self.src = _read(CI_GATE)

    def test_pytest_cmd_assigned_exactly_once(self) -> None:
        """``pytest_cmd = [`` 必须只出现 1 次，防多个定义点漂移。"""
        # 排除注释（注释里允许提及 pytest_cmd）
        code_lines = [
            line for line in self.src.split("\n") if not line.strip().startswith("#")
        ]
        code = "\n".join(code_lines)
        assigns = re.findall(r"pytest_cmd\s*=\s*\[", code)
        self.assertEqual(
            len(assigns),
            1,
            f"pytest_cmd 必须只在 ci_gate.py 中赋值 1 次 (找到 {len(assigns)} 处), "
            f"否则多个 pytest 调用配置漂移",
        )


if __name__ == "__main__":
    unittest.main()
