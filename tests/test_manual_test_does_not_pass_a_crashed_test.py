"""``scripts/manual_test.py``: a test that raised an error does not count as passed.

Each test function of the script returns ``True`` or ``False``, and the runner prints
``测试通过`` for ``True``. Three of them returned ``True`` from their ``except`` block, so
the summary called a crash a pass.
"""

from __future__ import annotations

import ast
import importlib.util
import sys
from pathlib import Path
from types import ModuleType
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parent.parent / "scripts" / "manual_test.py"


def _load_manual_test() -> ModuleType:
    """The script as a module (it puts ``scripts/`` on ``sys.path``)."""
    spec = importlib.util.spec_from_file_location("_aiia_manual_test_crash", SCRIPT)
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    with patch.object(sys, "path", list(sys.path)):
        spec.loader.exec_module(module)
    return module


def _returns_true_from_an_except_block() -> list[str]:
    tree = ast.parse(SCRIPT.read_text(encoding="utf-8"))
    found: list[str] = []
    for function in tree.body:
        if not (
            isinstance(function, ast.FunctionDef) and function.name.startswith("test_")
        ):
            continue
        for node in ast.walk(function):
            if not isinstance(node, ast.ExceptHandler):
                continue
            found.extend(
                f"{function.name}:{inner.lineno}"
                for inner in ast.walk(node)
                if isinstance(inner, ast.Return)
                and isinstance(inner.value, ast.Constant)
                and inner.value.value is True
            )
    return found


def test_no_test_function_passes_from_its_except_block() -> None:
    assert _returns_true_from_an_except_block() == []


def test_a_parallel_test_that_cannot_start_fails() -> None:
    module = _load_manual_test()

    # ``from ai_intervention_agent.server import launch_feedback_ui`` raises ImportError.
    with patch.dict(sys.modules, {"ai_intervention_agent.server": None}):
        assert module.test_parallel_tasks() is False
