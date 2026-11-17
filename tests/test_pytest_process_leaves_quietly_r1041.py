"""Pytest exit must not emit ``ResourceWarning``, stall on port probes, or touch real services.

``conftest`` cleans temp dirs in ``atexit`` instead of implicit ``TemporaryDirectory`` finalizers.
``forget_fake_service_processes`` drops mock ``ServiceManager`` processes so exit does not probe 8080.
"""

from __future__ import annotations

import json
import os
import socket
import subprocess
import sys
import textwrap
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock

import pytest

import tests.conftest as conftest_module
from ai_intervention_agent import service_manager
from ai_intervention_agent.server_config import WebUIConfig

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_DIR = REPO_ROOT / "src"

TEMP_DIR_PROBE = """
import tests.conftest as c

print(c._TEST_TMP_DIR.name)
"""

# 被测的“用例”：造一个新的管理器（很多真实用例就是这样），登记一个还在跑的假进程，然后什么也不清理。
CARELESS_TEST = """
import os
import subprocess
from unittest.mock import MagicMock

from ai_intervention_agent import service_manager
from ai_intervention_agent.server_config import WebUIConfig


def test_a_careless_test_leaves_a_running_fake_process_behind():
    service_manager.ServiceManager._instance = None
    manager = service_manager.ServiceManager()
    process = MagicMock(spec=subprocess.Popen)
    process.pid = 4242
    process.poll.return_value = None
    port = int(os.environ["AIIA_R1041_PORT"])
    manager.register_process("careless", process, WebUIConfig(host="127.0.0.1", port=port))
"""

# 驱动：监听 connect_ex（``is_web_service_running`` 用它探测端口），``pytest.main`` 返回之后记为“退出阶段”。
# 报告函数最先登记，所以在所有退出回调里最后执行，看得到前面全部回调做的事。
DRIVER = """
import atexit
import json
import socket
import sys

phase = ["tests"]
attempts = []
real_connect_ex = socket.socket.connect_ex


def spy(self, address):
    port = address[1] if isinstance(address, tuple) and len(address) > 1 else None
    attempts.append([phase[0], port])
    return real_connect_ex(self, address)


socket.socket.connect_ex = spy
atexit.register(
    lambda: print("EXIT_PROBES=" + json.dumps([p for when, p in attempts if when == "exit"]))
)

import pytest

code = pytest.main(sys.argv[1:])
phase[0] = "exit"
sys.exit(int(code))
"""


def _env(**extra: str) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTEST_")}
    env.pop(conftest_module._CONFIG_ENV, None)
    env.update(extra)
    return env


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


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


def _exit_probes(tmp_path: Path, *, with_repo_conftest: bool) -> list[int]:
    """新 pytest 进程里跑 ``CARELESS_TEST``，返回 ``pytest.main`` 返回之后连过的端口。"""
    test_file = tmp_path / "test_careless_r1041.py"
    test_file.write_text(textwrap.dedent(CARELESS_TEST), encoding="utf-8")
    port = _free_port()
    command = [
        sys.executable,
        "-c",
        DRIVER,
        "-c",
        str(REPO_ROOT / "pytest.ini"),
        "--rootdir",
        str(REPO_ROOT),
        "-p",
        "no:cacheprovider",
        "-q",
        "-o",
        "log_cli=false",
    ]
    if with_repo_conftest:
        command += ["-p", "tests.conftest"]
    command.append(str(test_file))
    done = subprocess.run(
        command,
        cwd=REPO_ROOT,
        env=_env(
            PYTHONPATH=str(SRC_DIR),
            AIIA_R1041_PORT=str(port),
            AI_INTERVENTION_AGENT_CONFIG_FILE=str(tmp_path / "config.toml"),
        ),
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    assert done.returncode == 0, f"{done.stdout}\n{done.stderr}"
    reported = [
        line for line in done.stdout.splitlines() if line.startswith("EXIT_PROBES=")
    ]
    assert len(reported) == 1, f"{done.stdout}\n{done.stderr}"
    probed: list[int] = json.loads(reported[0][len("EXIT_PROBES=") :])
    return [p for p in probed if p == port]


class TestExitDoesNotReachForRealPorts:
    def test_without_the_session_fixture_a_fake_process_makes_exit_probe_its_port(
        self, tmp_path: Path
    ) -> None:
        """对照：这个场景本身会让退出阶段去连端口，下面的“不连”不是空转得来的。"""
        assert _exit_probes(tmp_path, with_repo_conftest=False) != []

    def test_with_the_repo_conftest_exit_probes_nothing(self, tmp_path: Path) -> None:
        assert _exit_probes(tmp_path, with_repo_conftest=True) == []


@pytest.fixture
def manager(monkeypatch: pytest.MonkeyPatch) -> Any:
    """一个新的管理器，不改全局单例、不给 ``atexit`` 登记（用例结束时单例原样还回去）。"""
    monkeypatch.setattr(service_manager.ServiceManager, "_instance", None)
    monkeypatch.setattr(
        service_manager.ServiceManager, "_register_cleanup", lambda self: None
    )
    return service_manager.ServiceManager()


def _config(port: int = 8080) -> WebUIConfig:
    return WebUIConfig(host="127.0.0.1", port=port)


class TestForgetFakeServiceProcesses:
    def test_mock_processes_are_forgotten(self, manager: Any) -> None:
        running = MagicMock(spec=subprocess.Popen)
        running.pid = 4242
        running.poll.return_value = None
        manager.register_process("spec", running, _config())
        manager.register_process("plain", MagicMock(), _config(9999))

        forgotten = conftest_module.forget_fake_service_processes()

        assert forgotten >= 2
        assert manager._processes == {}

    def test_a_real_process_stays_registered(self, manager: Any) -> None:
        real = subprocess.Popen([sys.executable, "-c", "pass"])
        try:
            manager.register_process("real", real, _config())
            manager.register_process("fake", MagicMock(), _config())

            conftest_module.forget_fake_service_processes()

            assert list(manager._processes) == ["real"]
            assert manager._processes["real"]["process"] is real
        finally:
            real.wait(timeout=30)

    def test_something_that_only_looks_like_a_process_stays(self, manager: Any) -> None:
        stand_in = SimpleNamespace(pid=1, poll=lambda: None)
        manager.register_process("stand-in", stand_in, _config())

        conftest_module.forget_fake_service_processes()

        assert list(manager._processes) == ["stand-in"]

    def test_an_older_instance_is_cleaned_too(
        self, manager: Any, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager.register_process("old", MagicMock(), _config())
        monkeypatch.setattr(service_manager.ServiceManager, "_instance", None)
        newer = service_manager.ServiceManager()
        assert newer is not manager
        newer.register_process("new", MagicMock(), _config())

        conftest_module.forget_fake_service_processes()

        assert manager._processes == {}
        assert newer._processes == {}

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
