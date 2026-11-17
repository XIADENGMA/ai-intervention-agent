"""README 事实校验里收集 pytest 条数时须探测 ``uv`` 并回退 ``sys.executable``。

硬编码 ``["uv", "run", "pytest"]`` 在未装 uv 的环境会 ``FileNotFoundError``。
锁住：``_build_pytest_collect_cmd`` 存在、调用 ``shutil.which("uv")``、
uv 缺失时用 ``sys.executable``，且 ``_collect_pytest_test_count`` 必须通过该 helper。
"""

from __future__ import annotations

import ast
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TARGET = REPO_ROOT / "tests" / "test_readme_factual_claims_invariant_r233.py"


def _parse_module() -> ast.Module:
    return ast.parse(TARGET.read_text(encoding="utf-8"), filename=str(TARGET))


def _find_function(tree: ast.Module, name: str) -> ast.FunctionDef | None:
    for node in ast.walk(tree):
        if isinstance(node, ast.FunctionDef) and node.name == name:
            return node
    return None


class TestBuildPytestCollectCmdExists(unittest.TestCase):
    def test_helper_function_defined(self) -> None:
        tree = _parse_module()
        fn = _find_function(tree, "_build_pytest_collect_cmd")
        self.assertIsNotNone(
            fn,
            "``_build_pytest_collect_cmd`` helper must exist; "
            "do not inline ``['uv', 'run', ...]`` back into "
            "``_collect_pytest_test_count``.",
        )


class TestBuildPytestCollectCmdUsesPathProbe(unittest.TestCase):
    def test_helper_calls_shutil_which_uv(self) -> None:
        tree = _parse_module()
        fn = _find_function(tree, "_build_pytest_collect_cmd")
        assert fn is not None
        source = ast.unparse(fn)
        self.assertIn(
            "shutil.which",
            source,
            "helper must probe PATH via ``shutil.which`` so the "
            "subprocess.run call doesn't blow up with FileNotFoundError "
            "on systems without uv installed.",
        )
        probed = [
            call.args[0].value
            for call in ast.walk(fn)
            if isinstance(call, ast.Call)
            and ast.unparse(call.func) == "shutil.which"
            and call.args
            and isinstance(call.args[0], ast.Constant)
        ]
        self.assertEqual(
            probed,
            ["uv"],
            "the helper must probe specifically for the ``uv`` binary; "
            "otherwise the primary fast-path is unreachable.",
        )

    def test_helper_has_sys_executable_fallback(self) -> None:
        tree = _parse_module()
        fn = _find_function(tree, "_build_pytest_collect_cmd")
        assert fn is not None
        source = ast.unparse(fn)
        self.assertIn(
            "sys.executable",
            source,
            "helper must have a fallback branch that uses "
            "``sys.executable`` so the test still works without ``uv`` "
            "(e.g. pipx-installed pytest, system pip-installed pytest).",
        )
        words = {n.value for n in ast.walk(fn) if isinstance(n, ast.Constant)}
        self.assertIn(
            "-m",
            words,
            "the fallback must use ``python -m pytest`` form (not "
            "``python pytest``), which is the canonical way to invoke "
            "pytest from an arbitrary python interpreter.",
        )
        self.assertIn(
            "pytest",
            words,
            "the fallback must still target pytest; otherwise we're "
            "counting the wrong thing.",
        )


class TestCollectCallsHelper(unittest.TestCase):
    def test_collect_function_delegates_to_helper(self) -> None:
        tree = _parse_module()
        fn = _find_function(tree, "_collect_pytest_test_count")
        assert fn is not None, (
            "``_collect_pytest_test_count`` must still exist as the "
            "public entry point of the count probe."
        )
        source = ast.unparse(fn)
        self.assertIn(
            "_build_pytest_collect_cmd()",
            source,
            "``_collect_pytest_test_count`` must invoke the helper "
            "``_build_pytest_collect_cmd()`` rather than reconstructing "
            "the command in-line (which would re-introduce the bare "
            "``['uv', ...]`` regression).",
        )

    def test_collect_function_does_not_hardcode_uv_list(self) -> None:
        """Double-lock: even if someone adds a duplicate code path, no
        hard-coded ``"uv"`` string literal may appear at the top of any
        ``subprocess.run`` arg list inside ``_collect_pytest_test_count``."""
        tree = _parse_module()
        fn = _find_function(tree, "_collect_pytest_test_count")
        assert fn is not None
        for sub in ast.walk(fn):
            if not isinstance(sub, ast.Call):
                continue
            func = sub.func
            is_subprocess_run = (
                isinstance(func, ast.Attribute)
                and func.attr == "run"
                and isinstance(func.value, ast.Name)
                and func.value.id == "subprocess"
            )
            if not is_subprocess_run:
                continue
            if not sub.args:
                continue
            first_arg = sub.args[0]
            if isinstance(first_arg, ast.List) and first_arg.elts:
                head = first_arg.elts[0]
                if isinstance(head, ast.Constant) and head.value == "uv":
                    self.fail(
                        "``_collect_pytest_test_count`` must not "
                        "hard-code ``['uv', ...]`` as the subprocess.run "
                        "argv. Use ``_build_pytest_collect_cmd()`` so "
                        "non-uv environments work too."
                    )


class TestImportsAreRobust(unittest.TestCase):
    def test_module_imports_shutil_and_sys(self) -> None:
        source = TARGET.read_text(encoding="utf-8")
        self.assertIn(
            "import shutil",
            source,
            "module must import ``shutil`` so ``shutil.which`` is "
            "available to the helper.",
        )
        self.assertIn(
            "import sys",
            source,
            "module must import ``sys`` so ``sys.executable`` is "
            "available to the fallback.",
        )


if __name__ == "__main__":
    unittest.main()
