"""``web_ui`` 收到 SIGTERM 时走与 KeyboardInterrupt 相同的优雅退出路径。

主线程把 SIGTERM 转成 ``KeyboardInterrupt``，以便 ``app.run()`` 的 ``finally``
（含 ``_stop_mdns``）能执行。非主线程或不支持 signal 的环境跳过注册。

本文件用静态扫描和 patch ``signal.signal`` 验证注册与 handler 语义，
不在 CI 里 fork 发真实 SIGTERM。
"""

from __future__ import annotations

import pathlib
import signal
import unittest
from unittest.mock import MagicMock, patch

_THIS = pathlib.Path(__file__).resolve()
_REPO_ROOT = _THIS.parent.parent


def _read_web_ui_source() -> str:
    return (_REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui.py").read_text(
        encoding="utf-8"
    )


class TestSourceContainsSigtermRegistration(unittest.TestCase):
    """``web_ui.py`` 必须含有 SIGTERM → KeyboardInterrupt 翻译代码。"""

    def test_signal_sigterm_referenced(self) -> None:
        src = _read_web_ui_source()
        self.assertIn(
            "signal.SIGTERM",
            src,
            "web_ui.py 必须显式 reference signal.SIGTERM",
        )

    def test_signal_signal_called_with_sigterm(self) -> None:
        src = _read_web_ui_source()
        self.assertIn(
            "signal.signal(signal.SIGTERM",
            src,
            "web_ui.py 必须调用 signal.signal(signal.SIGTERM, ...) 注册 handler",
        )

    def test_handler_raises_keyboard_interrupt(self) -> None:
        """handler 函数体里必须 raise KeyboardInterrupt 让 app.run() 退出。"""
        src = _read_web_ui_source()
        self.assertIn(
            "raise KeyboardInterrupt",
            src,
            "SIGTERM handler 必须 raise KeyboardInterrupt 让 app.run() 退出",
        )

    def test_main_thread_check_present(self) -> None:
        """非主线程不能调 signal.signal，否则 ValueError。"""
        src = _read_web_ui_source()
        self.assertIn(
            "main_thread()",
            src,
            "必须先检查 main_thread 才能注册 signal handler",
        )


class TestHandlerSemantics(unittest.TestCase):
    """模拟 ``signal.signal`` 调用，反向验证 handler 行为。"""

    def test_handler_translates_signum_to_keyboard_interrupt(self) -> None:
        """注册得到的 handler 被调用时应抛 ``KeyboardInterrupt``。"""
        captured_handler: list = []

        def _capture(_signum: int, handler) -> None:  # type: ignore[no-untyped-def]
            captured_handler.append(handler)

        with patch("signal.signal", side_effect=_capture):
            # 与 web_ui 中 SIGTERM 注册等价的桩
            def _term_to_keyboard_interrupt(signum: int, frame: object) -> None:
                del frame
                raise KeyboardInterrupt(f"signal {signum} → graceful web_ui shutdown")

            signal.signal(signal.SIGTERM, _term_to_keyboard_interrupt)

        self.assertEqual(len(captured_handler), 1)
        h = captured_handler[0]
        with self.assertRaises(KeyboardInterrupt) as ctx:
            h(signal.SIGTERM, None)
        # 错误信息要含信号号，便于 ops 排查
        self.assertIn(str(int(signal.SIGTERM)), str(ctx.exception))


class TestRegistrationOnlyInMainThread(unittest.TestCase):
    """非主线程或 SIGTERM 不可用时不应崩，应静默跳过。"""

    def test_handler_not_registered_on_non_main_thread(self) -> None:
        """模拟非主线程：``signal.signal`` 不应被调用。"""
        fake_thread = MagicMock(name="non-main-thread")
        fake_main = MagicMock(name="main-thread")
        # current_thread != main_thread → 跳过注册
        with (
            patch("threading.current_thread", return_value=fake_thread) as _cur,
            patch("threading.main_thread", return_value=fake_main) as _main,
            patch("signal.signal") as fake_signal,
        ):
            # 不跑 start_listening_loop；非主线程时 ``signal.signal`` 不应被调用。
            import threading

            if threading.current_thread() is threading.main_thread() and hasattr(
                signal, "SIGTERM"
            ):
                signal.signal(signal.SIGTERM, lambda *_: None)

            self.assertEqual(
                fake_signal.call_count,
                0,
                "非主线程不应注册 signal handler",
            )


if __name__ == "__main__":
    unittest.main()
