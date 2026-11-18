"""``manual_test.py`` 收到 Ctrl-C 或 SIGTERM 后必须退出，哪怕还有一个提问在等回复。

``--thread-timeout 0`` 表示无限等待。等待提问的线程若不是 daemon 线程，脚本打印
“程序已安全退出”之后进程仍会活着，只能 ``kill -9``。
"""

from __future__ import annotations

import importlib.util
import sys
import threading
from pathlib import Path
from types import ModuleType
from typing import Any
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parent.parent / "scripts" / "manual_test.py"


def load_manual_test() -> ModuleType:
    """把 ``scripts/manual_test.py`` 当模块加载（它会把 ``scripts/`` 放进 ``sys.path``）。"""
    spec = importlib.util.spec_from_file_location("_aiia_manual_test_exit", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    with patch.object(sys, "path", list(sys.path)):
        spec.loader.exec_module(module)
    return module


def test_the_thread_of_a_waiting_question_is_a_daemon() -> None:
    module = load_manual_test()
    release = threading.Event()

    def wait_for_a_reply(*_args: Any, **_kwargs: Any) -> None:
        release.wait(10)

    with patch("ai_intervention_agent.server.launch_feedback_ui", wait_for_a_reply):
        thread, _result = module._launch_task_in_thread("prompt", [], 5)
        try:
            assert thread.is_alive()
            assert thread.daemon is True
        finally:
            release.set()
            thread.join(timeout=10)
    assert not thread.is_alive()
