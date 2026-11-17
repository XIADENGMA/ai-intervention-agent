"""A plain ``pytest`` run prints no warning or error lines when every test passes.

Many tests walk a failure path on purpose, and the code under test logs ``WARNING`` and ``ERROR``
lines (some with a traceback) for it. With live logging on, a run in which every test passed
looked as if it had failed. ``pytest.ini`` keeps live logging off. A test that fails still prints
the log it captured, because that log is what explains the failure.

The process also stays quiet when it exits. A test that reloads ``enhanced_logging`` puts the
``stderr`` sink back, and the exit callback of the service manager then wrote its ``DEBUG`` and
``INFO`` lines to the terminal, in some ``xdist`` workers only. The session fixture of ``conftest``
removes the sinks again when the session ends.
"""

from __future__ import annotations

import configparser
import os
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PYTEST_INI = REPO_ROOT / "pytest.ini"
EXIT_LINE = "所有服务进程清理完成"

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


RELOADS_THE_LOGGING_MODULE = """
import importlib
import logging

import ai_intervention_agent.enhanced_logging as enhanced_logging
from ai_intervention_agent import service_manager


def test_a_test_that_reloads_the_logging_module():
    service_manager.ServiceManager._instance = None
    service_manager.ServiceManager()
    importlib.reload(enhanced_logging)
    logging.getLogger("ai_intervention_agent.service_manager").setLevel(logging.DEBUG)
"""


def _run_pytest(tmp_path: Path, source: str) -> subprocess.CompletedProcess[str]:
    """A fresh pytest process with the repo's ``pytest.ini`` and no option that changes the log output."""
    test_file = tmp_path / "test_probe.py"
    test_file.write_text(source, encoding="utf-8")
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTEST_")}
    return subprocess.run(
        [
            sys.executable,
            "-m",
            "pytest",
            "-c",
            str(PYTEST_INI),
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


def test_live_logging_is_off_in_the_pytest_config() -> None:
    parser = configparser.ConfigParser(interpolation=None)
    parser.read(PYTEST_INI, encoding="utf-8")
    assert parser.getboolean("pytest", "log_cli") is False


def test_python_warnings_still_fail_the_tests() -> None:
    parser = configparser.ConfigParser(interpolation=None)
    parser.read(PYTEST_INI, encoding="utf-8")
    assert "error" in parser.get("pytest", "filterwarnings").split()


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


def _run_with_the_logging_reload(
    tmp_path: Path, *, with_repo_conftest: bool
) -> subprocess.CompletedProcess[str]:
    """A fresh pytest process that runs ``RELOADS_THE_LOGGING_MODULE``, with or without the repo ``conftest``."""
    test_file = tmp_path / "test_reload_probe.py"
    test_file.write_text(RELOADS_THE_LOGGING_MODULE, encoding="utf-8")
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTEST_")}
    env["PYTHONPATH"] = str(REPO_ROOT / "src")
    env["AI_INTERVENTION_AGENT_CONFIG_FILE"] = str(tmp_path / "config.toml")
    command = [
        sys.executable,
        "-m",
        "pytest",
        "-c",
        str(PYTEST_INI),
        "--rootdir",
        str(REPO_ROOT),
        "-p",
        "no:cacheprovider",
        "-q",
    ]
    if with_repo_conftest:
        command += ["-p", "tests.conftest"]
    command.append(str(test_file))
    return subprocess.run(
        command,
        cwd=REPO_ROOT,
        env=env,
        capture_output=True,
        text=True,
        timeout=180,
        check=False,
    )


def test_without_the_session_fixture_the_exit_callback_prints_its_lines(
    tmp_path: Path,
) -> None:
    """Control: this probe does make the lines, so the next test is not quiet by accident."""
    done = _run_with_the_logging_reload(tmp_path, with_repo_conftest=False)
    output = done.stdout + done.stderr
    assert done.returncode == 0, output
    assert "1 passed" in output
    assert EXIT_LINE in output, output


def test_with_the_session_fixture_the_process_leaves_quietly(tmp_path: Path) -> None:
    done = _run_with_the_logging_reload(tmp_path, with_repo_conftest=True)
    output = done.stdout + done.stderr
    assert done.returncode == 0, output
    assert "1 passed" in output
    assert EXIT_LINE not in output, output
    assert "DEBUG" not in output and "INFO" not in output, output
