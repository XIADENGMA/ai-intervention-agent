"""Web UI 子进程在 cp936/cp1252/ASCII 等 stdout 下仍须能启动；``--print-config`` 管道输出须为合法 JSON。

``WebFeedbackUI.run()`` 启动前 ``print`` 中文与 emoji；strict stdout 会抛 ``UnicodeEncodeError``
并令 MCP 侧误判端口占用。修复：子进程环境 ``PYTHONIOENCODING=utf-8:backslashreplace``；
``run()`` 对 stdio 使用 ``backslashreplace``；``--print-config`` 在窄编码下用 ``\\u`` 转义仍输出合法 JSON。

测试覆盖启动器环境、受限 ``run()``、真实子进程编码、以及 ``--print-config`` 在窄/宽 stdout 下的行为。
"""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import textwrap
import threading
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest

from ai_intervention_agent import service_manager, web_ui
from ai_intervention_agent.server_config import WebUIConfig

SCRIPT_DIR = Path(service_manager.__file__).resolve().parent


class _Spawn:
    def __init__(self) -> None:
        self.calls: list[tuple[list[str], dict[str, Any]]] = []

    def health(self, config: Any) -> bool:
        return bool(self.calls)

    def popen(self, args: list[str], **kwargs: Any) -> MagicMock:
        self.calls.append((args, kwargs))
        process = MagicMock()
        process.pid = 4242
        process.poll.return_value = None
        return process


@pytest.fixture
def spawn() -> Any:
    state = _Spawn()
    service_manager.ServiceManager._instance = None
    service_manager.ServiceManager._lock = threading.Lock()
    with (
        patch.object(service_manager, "NOTIFICATION_AVAILABLE", False),
        patch.object(service_manager, "health_check_service", state.health),
        patch.object(service_manager, "_is_port_available", lambda host, port: True),
        patch.object(service_manager.subprocess, "Popen", state.popen),
        patch.object(service_manager, "_get_web_ui_log_path", return_value=None),
    ):
        yield state
    service_manager.ServiceManager._instance = None


class TestTheLauncher:
    def test_the_child_gets_a_utf8_stdout_that_never_raises(
        self, spawn: _Spawn
    ) -> None:
        service_manager.start_web_service(
            WebUIConfig(host="127.0.0.1", port=18999), SCRIPT_DIR
        )

        assert len(spawn.calls) == 1
        env = spawn.calls[0][1]["env"]
        assert env["PYTHONIOENCODING"] == "utf-8:backslashreplace"

    def test_the_rest_of_the_environment_is_inherited(
        self, spawn: _Spawn, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setenv("AIIA_R786_MARKER", "kept")
        monkeypatch.setenv("PYTHONIOENCODING", "latin-1")

        service_manager.start_web_service(
            WebUIConfig(host="127.0.0.1", port=18999), SCRIPT_DIR
        )

        env = spawn.calls[0][1]["env"]
        assert env["AIIA_R786_MARKER"] == "kept"
        assert env["PATH"] == os.environ["PATH"]
        # 这个进程自己的环境不被改
        assert os.environ["PYTHONIOENCODING"] == "latin-1"


def _quiet_ui(monkeypatch: pytest.MonkeyPatch) -> web_ui.WebFeedbackUI:
    ui = web_ui.WebFeedbackUI("hello", host="127.0.0.1", port=18999)
    monkeypatch.setattr(ui.app, "run", lambda **kwargs: None)
    monkeypatch.setattr(ui, "_start_mdns_if_needed", lambda: None)
    return ui


class TestRunUnderAnAsciiStdout:
    def test_it_does_not_raise_and_writes_escapes(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        raw = io.BytesIO()
        strict = io.TextIOWrapper(raw, encoding="ascii", errors="strict")
        monkeypatch.setattr(sys, "stdout", strict)
        monkeypatch.setattr(web_ui.signal, "signal", lambda *args, **kwargs: None)

        _quiet_ui(monkeypatch).run()

        strict.flush()
        written = raw.getvalue().decode("ascii")
        assert "Web" in written
        # 中文以转义序列的形式写出，emoji 也是
        assert "\\u53cd\\u9988" in written
        assert "\\U0001f504" in written


CHILD = textwrap.dedent(
    """
    import signal
    from ai_intervention_agent import web_ui

    signal.signal = lambda *args, **kwargs: None
    ui = web_ui.WebFeedbackUI("hello", host="127.0.0.1", port=18999)
    ui.app.run = lambda **kwargs: None
    ui._start_mdns_if_needed = lambda: None
    ui.run()
    """
)


@pytest.mark.parametrize("encoding", ["cp936", "cp1252", "ascii"])
def test_a_real_child_with_a_legacy_stdout_starts(
    encoding: str, tmp_path: Path
) -> None:
    env = {
        **os.environ,
        "PYTHONIOENCODING": encoding,
        "AI_INTERVENTION_AGENT_CONFIG_FILE": str(tmp_path / "config.toml"),
    }

    done = subprocess.run(
        [sys.executable, "-c", CHILD],
        env=env,
        cwd=tmp_path,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        timeout=120,
        check=False,
    )

    assert b"Traceback" not in done.stderr, done.stderr.decode("ascii", "replace")
    assert done.returncode == 0


PRINT_CONFIG = (
    "import sys; from ai_intervention_agent.server import main; "
    "main(['--print-config'])"
)


def _print_config(
    tmp_path: Path, **extra_env: str
) -> subprocess.CompletedProcess[bytes]:
    env = {
        **os.environ,
        "AI_INTERVENTION_AGENT_CONFIG_FILE": str(tmp_path / "config.toml"),
        **extra_env,
    }
    return subprocess.run(
        [sys.executable, "-c", PRINT_CONFIG],
        env=env,
        cwd=tmp_path,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=120,
        check=False,
    )


class TestPrintConfig:
    """``--print-config | jq``：stdout 编码装不下中文时输出仍是合法 JSON。"""

    @pytest.mark.parametrize("encoding", ["cp1252", "ascii"])
    def test_the_output_is_valid_json_under_a_legacy_stdout(
        self, encoding: str, tmp_path: Path
    ) -> None:
        done = _print_config(tmp_path, PYTHONIOENCODING=encoding)

        assert done.returncode == 0, done.stderr.decode("ascii", "replace")
        payload = json.loads(done.stdout.decode(encoding))
        assert "请立即调用" in payload["sections"]["feedback"]["resubmit_prompt"]

    def test_a_utf8_stdout_keeps_the_chinese_readable(self, tmp_path: Path) -> None:
        done = _print_config(tmp_path, PYTHONIOENCODING="utf-8")

        assert done.returncode == 0, done.stderr.decode("utf-8", "replace")
        text = done.stdout.decode("utf-8")
        assert "请立即调用" in text
        assert "\\u8bf7" not in text
