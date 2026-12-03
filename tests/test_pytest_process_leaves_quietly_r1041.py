"""Pytest exit must not emit ``ResourceWarning``, stall on port probes, or touch real services.

``conftest`` cleans temp dirs in ``atexit`` instead of implicit ``TemporaryDirectory`` finalizers.
``forget_fake_service_processes`` drops mock ``ServiceManager`` processes so exit does not probe 8080.

The Rust cutover removed the Python code that this file tested. Only the checks of the test session itself stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock

import tests.conftest as conftest_module

REPO_ROOT = Path(__file__).resolve().parent.parent

TEMP_DIR_PROBE = """
import tests.conftest as c

print(c._TEST_TMP_DIR.name)
"""


def _env(**extra: str) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTEST_")}
    env.pop(conftest_module._CONFIG_ENV, None)
    env.update(extra)
    return env


class TestTheSessionTempDirGoesAwayQuietly:
    def test_nothing_is_said_at_exit_and_the_directory_is_gone(self) -> None:
        done = subprocess.run(
            [sys.executable, "-W", "always::ResourceWarning", "-c", TEMP_DIR_PROBE],
            cwd=REPO_ROOT,
            env=_env(),
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        assert done.returncode == 0, done.stderr
        assert done.stderr == "", done.stderr
        directory = Path(done.stdout.strip())
        assert directory.name.startswith(conftest_module._TEST_TMP_PREFIX)
        assert not directory.exists(), f"{directory} was left behind"


class TestForgetFakeServiceProcesses:
    def test_the_class_is_recognized_by_name_and_module(self) -> None:
        """模块被 ``reload`` 过之后，旧实例属于旧的类对象，``isinstance`` 认不出。"""
        old_class = type(
            "ServiceManager",
            (),
            {"__module__": "ai_intervention_agent.service_manager"},
        )
        elsewhere = type("ServiceManager", (), {"__module__": "some.other.module"})
        reloaded: Any = old_class()
        reloaded._processes = {"x": {"process": MagicMock()}}
        stranger: Any = elsewhere()
        stranger._processes = {"x": {"process": MagicMock()}}

        conftest_module.forget_fake_service_processes()

        assert reloaded._processes == {}
        assert list(stranger._processes) == ["x"]
