"""没有参数解析器的脚本也要正确回应 ``--help``：打印用法，退出码 0，不做脚本本身的事。

``smoke_test_r50.py`` 曾把 ``--help`` 当成“开始冒烟”，会真起一个 Web UI；
``silent_failure_audit.py`` 曾对 ``--help`` 报 ``Unknown command`` 并以 2 退出。
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPTS = REPO_ROOT / "scripts"


def run_script(name: str, *args: str) -> subprocess.CompletedProcess[str]:
    env = {
        key: value
        for key, value in os.environ.items()
        if key != "AI_INTERVENTION_AGENT_CONFIG_FILE"
    }
    return subprocess.run(
        [sys.executable, str(SCRIPTS / name), *args],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        cwd=REPO_ROOT,
        env=env,
    )


@pytest.mark.parametrize("flag", ["-h", "--help"])
def test_the_audit_script_prints_its_usage(flag: str) -> None:
    result = run_script("silent_failure_audit.py", flag)
    assert result.returncode == 0
    assert "update-baseline" in result.stdout
    assert "Unknown command" not in result.stdout
    assert result.stderr == ""


def test_the_audit_script_still_rejects_an_unknown_command() -> None:
    result = run_script("silent_failure_audit.py", "frobnicate")
    assert result.returncode == 2
    assert "Unknown command: frobnicate" in result.stdout


@pytest.mark.parametrize("flag", ["-h", "--help"])
def test_the_smoke_script_prints_its_description_and_starts_nothing(flag: str) -> None:
    result = run_script("smoke_test_r50.py", flag)
    assert result.returncode == 0
    assert "smoke_test_r50.py" in result.stdout
    assert "[1/5]" not in result.stdout
    assert result.stderr == ""
