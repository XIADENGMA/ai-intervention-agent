"""退出过程中触发的通知重试定时器不得打 ERROR traceback。

CPython 在 ``atexit`` 之前会先关掉线程池，此时 ``_shutdown_called`` 仍为假。
``_process_event`` 在 ``submit`` 被拒绝且解释器正在退出时静默跳过；正常运行时仍
记 ERROR。测试覆盖静默路径、ERROR 路径、``_interpreter_is_exiting()`` 与真实退出子进程。
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import textwrap
import threading
import unittest
from unittest.mock import MagicMock, patch

from ai_intervention_agent import notification_manager as nm_module
from ai_intervention_agent.notification_manager import NotificationType
from tests.test_notification_shutdown_race_r114 import _make_event, _make_manager

_LOGGER_NAME = "ai_intervention_agent.notification_manager"


class TestAnExecutorFlaggedByTheInterpreter(unittest.TestCase):
    def setUp(self) -> None:
        self.mgr = _make_manager()
        provider = MagicMock()
        provider.send.return_value = True
        self.mgr.register_provider(NotificationType.WEB, provider)
        # What CPython's worker does at interpreter exit: the executor is closed,
        # NotificationManager.shutdown() has not been called.
        self.mgr._executor.shutdown(wait=False)
        self.assertFalse(self.mgr._shutdown_called)

    def tearDown(self) -> None:
        try:
            self.mgr.shutdown(wait=True)
        except Exception:
            pass

    def test_a_refused_submit_while_exiting_is_skipped_quietly(self) -> None:
        event = _make_event(id="r777_exiting", max_retries=3)

        with (
            patch.object(nm_module, "_interpreter_is_exiting", return_value=True),
            self.assertLogs(_LOGGER_NAME, level="DEBUG") as logs,
        ):
            self.mgr._process_event(event)

        self.assertTrue(
            any("解释器正在退出，线程池已拒绝新任务" in line for line in logs.output),
            f"the skip should leave a DEBUG line: {logs.output}",
        )
        loud = [line for line in logs.output if line.startswith(("ERROR", "WARNING"))]
        self.assertEqual(loud, [], "exit-time skip must not log ERROR or WARNING")
        self.assertEqual(event.retry_count, 0, "no retry may be counted")
        self.assertEqual(self.mgr._delayed_timers, {}, "no retry may be scheduled")

    def test_the_same_refusal_while_the_app_runs_is_still_an_error(self) -> None:
        event = _make_event(id="r777_running", max_retries=0)

        with self.assertLogs(_LOGGER_NAME, level="ERROR") as logs:
            self.mgr._process_event(event)

        self.assertTrue(
            any("处理通知事件失败" in line for line in logs.output),
            f"a closed pool while the app runs must stay visible: {logs.output}",
        )


class TestTheExitProbe(unittest.TestCase):
    def test_it_is_false_while_the_program_runs(self) -> None:
        self.assertFalse(nm_module._interpreter_is_exiting())

    def test_it_follows_the_main_thread(self) -> None:
        main = MagicMock()
        main.is_alive.return_value = False
        with patch.object(threading, "main_thread", return_value=main):
            self.assertTrue(nm_module._interpreter_is_exiting())
        main.is_alive.return_value = True
        with patch.object(threading, "main_thread", return_value=main):
            self.assertFalse(nm_module._interpreter_is_exiting())


_CHILD = textwrap.dedent(
    """
    import atexit
    import logging
    import sys
    import threading
    import time

    logging.basicConfig(
        level=logging.DEBUG,
        stream=sys.stderr,
        format="%(levelname)s %(name)s %(message)s",
    )

    from ai_intervention_agent.notification_manager import (
        NotificationTrigger,
        NotificationType,
        notification_manager as manager,
    )


    class AlwaysFails:
        def send(self, *args, **kwargs):
            return False


    manager.config.enabled = True
    manager.config.retry_delay = 1
    manager.config.retry_count = 3
    manager.config.fallback_enabled = False
    manager.register_provider(NotificationType.SOUND, AlwaysFails())
    manager.send_notification(
        title="t",
        message="m",
        trigger=NotificationTrigger.IMMEDIATE,
        types=[NotificationType.SOUND],
        skip_unavailable=False,
    )


    def hold_the_exit_window_open():
        # atexit handlers run after threading._shutdown() has flagged the executors
        # and before NotificationManager.shutdown() (registered earlier, so it runs later).
        print("main thread alive in atexit:", threading.main_thread().is_alive(), flush=True)
        time.sleep(2.5)


    atexit.register(hold_the_exit_window_open)
    """
)


class TestARealInterpreterExit(unittest.TestCase):
    def test_a_retry_firing_while_the_process_exits_makes_no_noise(self) -> None:
        with tempfile.TemporaryDirectory() as home:
            env = {
                **os.environ,
                "HOME": home,
                "XDG_CONFIG_HOME": os.path.join(home, ".config"),
                "AI_INTERVENTION_AGENT_CONFIG_FILE": os.path.join(home, "config.toml"),
                "PYTHONDONTWRITEBYTECODE": "1",
            }
            proc = subprocess.run(
                [sys.executable, "-c", _CHILD],
                cwd=home,
                env=env,
                capture_output=True,
                text=True,
                timeout=120,
                check=False,
            )

        self.assertEqual(proc.returncode, 0, proc.stderr[-3000:])
        self.assertIn("main thread alive in atexit: False", proc.stdout)
        # 旧实现会打 ERROR 与 traceback，不是 DEBUG 跳过。
        errors = [
            line
            for line in proc.stderr.splitlines()
            if line.startswith("ERROR") or " - ERROR - " in line
        ]
        self.assertEqual(errors, [], proc.stderr[-3000:])
        self.assertNotIn("Traceback", proc.stderr, proc.stderr[-3000:])
        self.assertNotIn("处理通知事件失败", proc.stderr, proc.stderr[-3000:])


if __name__ == "__main__":
    unittest.main()
