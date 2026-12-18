"""A plain ``pytest`` run prints no warning or error lines when every test passes.

Many tests walk a failure path on purpose, and the code under test logs ``WARNING`` and ``ERROR``
lines (some with a traceback) for it. With live logging on, a run in which every test passed
looked as if it had failed. The ``[tool.pytest.ini_options]`` table of ``pyproject.toml`` keeps live
logging off. A test that fails still prints
the log it captured, because that log is what explains the failure.

The Rust cutover removed the Python code that this file tested. The two tests of the exit callback ran a nested pytest that imported the removed package, so they are gone. The checks of the pytest config and of the log capture stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import os
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
PYPROJECT = REPO_ROOT / "pyproject.toml"

PASSING_TEST_WITH_LOGS = """
import logging


def test_a_failure_path_that_the_test_expects():
    logger = logging.getLogger("quiet_probe")
    logger.warning("probe warning line")
    logger.error("probe error line", exc_info=(ValueError, ValueError("probe"), None))
"""

FAILING_TEST_WITH_LOGS = """
import logging


def test_a_test_that_fails():
    logging.getLogger("quiet_probe").warning("probe warning line")
    assert False, "probe failure"
"""


def _run_pytest(tmp_path: Path, source: str) -> subprocess.CompletedProcess[str]:
    """A fresh pytest process with the pytest settings of the repo and no option that changes the log output."""
    test_file = tmp_path / "test_probe.py"
    test_file.write_text(source, encoding="utf-8")
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTEST_")}
    return subprocess.run(
        [
            sys.executable,
            "-m",
            "pytest",
            "-c",
            str(PYPROJECT),
            "--rootdir",
            str(tmp_path),
            "-p",
            "no:cacheprovider",
            str(test_file),
        ],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        timeout=180,
        check=False,
    )


def _pytest_settings() -> dict[str, Any]:
    """The ``[tool.pytest.ini_options]`` table. Root ``pytest.ini`` is gone: pytest reads this table."""
    with PYPROJECT.open("rb") as handle:
        return tomllib.load(handle)["tool"]["pytest"]["ini_options"]


def test_no_pytest_ini_hides_the_settings_of_pyproject() -> None:
    # pytest reads the first of ``pytest.ini``, ``.pytest.ini`` and ``pyproject.toml`` that has a pytest
    # table, so a ``pytest.ini`` that comes back would switch the settings below off without a sound.
    assert not (REPO_ROOT / "pytest.ini").exists()
    assert not (REPO_ROOT / ".pytest.ini").exists()
    assert _pytest_settings()


def test_live_logging_is_off_in_the_pytest_config() -> None:
    assert _pytest_settings()["log_cli"] is False


def test_python_warnings_still_fail_the_tests() -> None:
    assert "error" in _pytest_settings()["filterwarnings"]


def test_a_passing_test_leaves_no_log_line_on_the_console(tmp_path: Path) -> None:
    done = _run_pytest(tmp_path, PASSING_TEST_WITH_LOGS)
    output = done.stdout + done.stderr
    assert done.returncode == 0, output
    assert "1 passed" in output
    for text in ("probe warning line", "probe error line", "live log", "Traceback"):
        assert text not in output, output


def test_a_failing_test_still_shows_the_log_it_captured(tmp_path: Path) -> None:
    done = _run_pytest(tmp_path, FAILING_TEST_WITH_LOGS)
    output = done.stdout + done.stderr
    assert done.returncode == 1, output
    assert "Captured log call" in output
    assert "probe warning line" in output
