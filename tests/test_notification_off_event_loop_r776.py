"""Task notifications must not block the MCP event loop.

``send_notification`` waited on channels on the async thread and could freeze the server for
``bark_timeout`` seconds. Notifications now run in a worker thread; errors log WARNING only.
Cancels between task creation and wait must close the task. ``interactive_feedback`` must not call
``send_notification`` directly.

矩阵：A 慢渠道时循环仍转；B/C 取消窗口；D 异常不丢任务；E 源码契约。
"""

from __future__ import annotations

import asyncio
import contextlib
import inspect
import threading
import time
from collections.abc import Awaitable, Callable
from typing import Any
from unittest.mock import MagicMock

import anyio
import pytest

import ai_intervention_agent.server_feedback as server
from ai_intervention_agent.server_config import WebUIConfig

TASK_ID = "t-notify"
TASKS_URL = "http://127.0.0.1:18998/api/tasks"
CLOSE_URL = f"{TASKS_URL}/{TASK_ID}/close"


class _Client:
    """记录 POST；``hold_task_post`` 让建任务的 POST 一直挂着（模拟请求在途）。

    ``await asyncio.sleep(0)`` 模拟真实网络请求一定会挂起：``AsyncMock`` 本身不挂起，
    取消就没有机会被送达。
    """

    def __init__(self, *, hold_task_post: bool = False) -> None:
        self.posts: list[str] = []
        self.task_post_started = asyncio.Event()
        self.closed = asyncio.Event()
        self._hold = hold_task_post

    async def post(self, url: str, **_kwargs: Any) -> MagicMock:
        await asyncio.sleep(0)
        self.posts.append(url)
        if url.endswith("/close"):
            self.closed.set()
        elif self._hold:
            self.task_post_started.set()
            await asyncio.Event().wait()
        return MagicMock(status_code=200)


class _Harness:
    def __init__(
        self,
        monkeypatch: pytest.MonkeyPatch,
        web_ui_config: WebUIConfig | None = None,
    ) -> None:
        self.monkeypatch = monkeypatch
        self.notifier = MagicMock()
        self.notifier.send_notification.return_value = "event-1"
        self.client = _Client()
        self.waited: list[str] = []

        async def noop(*_args: Any, **_kwargs: Any) -> None:
            return None

        async def finished(task_id: str, **_kwargs: Any) -> dict[str, str]:
            self.waited.append(task_id)
            return {"interactive_feedback": "the answer"}

        sm = server.service_manager
        web_ui = web_ui_config or WebUIConfig(host="127.0.0.1", port=18998)
        monkeypatch.setattr(sm, "get_web_ui_config", lambda: (web_ui, 30))
        monkeypatch.setattr(sm, "get_async_client", lambda _config: self.client)
        monkeypatch.setattr(sm, "ensure_web_ui_running", noop)
        monkeypatch.setattr(server, "wait_for_task_completion", finished)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        monkeypatch.setattr(server, "notification_manager", self.notifier)
        monkeypatch.setattr(server.server_config, "_generate_task_id", lambda: TASK_ID)

    def use_client(self, client: _Client) -> None:
        self.client = client

    def call(self) -> Awaitable[list[Any]]:
        return server.interactive_feedback(
            message="hello",
            predefined_options=None,
            feedback_placeholder=None,
            header_label=None,
            loop_id=None,
            loop_objective=None,
            loop_phase=None,
            success_criteria=None,
            iteration_label=None,
            ctx=None,
        )


@pytest.fixture
def harness(monkeypatch: pytest.MonkeyPatch) -> _Harness:
    return _Harness(monkeypatch)


async def _until_idle() -> None:
    for _ in range(200):
        if not server._DETACHED_CLEANUPS:
            return
        await asyncio.sleep(0.01)


class TestTheEventLoopKeepsRunning:
    def test_ticks_continue_while_a_channel_is_slow(self, harness: _Harness) -> None:
        window: list[float] = []

        def slow_channel(**_kwargs: Any) -> str:
            window.append(time.monotonic())
            time.sleep(0.8)
            window.append(time.monotonic())
            return "event-1"

        harness.notifier.send_notification.side_effect = slow_channel

        async def main() -> list[float]:
            ticks: list[float] = []

            async def ticker() -> None:
                while True:
                    await asyncio.sleep(0.01)
                    ticks.append(time.monotonic())

            task = asyncio.ensure_future(ticker())
            try:
                await harness.call()
            finally:
                task.cancel()
                with contextlib.suppress(asyncio.CancelledError):
                    await task
            return ticks

        ticks = asyncio.run(main())

        started, ended = window
        during = [t for t in ticks if started < t < ended]
        assert len(during) >= 10, (
            f"event loop ran {len(during)} ticks while the channel was busy"
        )

    def test_the_notification_does_not_run_on_the_loop_thread(
        self, harness: _Harness
    ) -> None:
        seen: list[int] = []
        harness.notifier.send_notification.side_effect = lambda **_kwargs: (
            seen.append(threading.get_ident()) or "event-1"
        )
        harness.notifier.refresh_config_from_file.side_effect = lambda: seen.append(
            threading.get_ident()
        )

        async def main() -> int:
            await harness.call()
            return threading.get_ident()

        loop_thread = asyncio.run(main())

        assert len(seen) == 2
        assert loop_thread not in seen

    def test_the_task_is_still_waited_for_afterwards(self, harness: _Harness) -> None:
        result = asyncio.run(_collect(harness))

        assert harness.waited == [TASK_ID]
        assert "the answer" in result[0].text
        harness.notifier.send_notification.assert_called_once()
        kwargs = harness.notifier.send_notification.call_args.kwargs
        assert kwargs["metadata"] == {
            "task_id": TASK_ID,
            "source": "interactive_feedback",
        }
        assert kwargs["skip_unavailable"] is True


async def _collect(harness: _Harness) -> list[Any]:
    return await harness.call()


async def _cancel_like_the_mcp_runner(
    harness: _Harness,
    client: _Client,
    *,
    armed: Callable[[], Awaitable[None]],
    release: threading.Event | None = None,
) -> list[str]:
    """用 anyio cancel scope 取消 ``interactive_feedback``，和 MCP SDK 取消请求一致。

    ``release`` 让一直卡着的通知线程在断言之前放行：``asyncio.run`` 收尾时会等默认
    线程池里的线程结束，不放行就得等满它自己的安全超时。
    """
    outcome: list[str] = []

    async def handler() -> None:
        try:
            await harness.call()
        except asyncio.CancelledError:
            outcome.append("cancelled")
            raise

    try:
        async with anyio.create_task_group() as group:
            group.start_soon(handler)
            await armed()
            group.cancel_scope.cancel()
        await asyncio.wait_for(client.closed.wait(), 5)
        await _until_idle()
    finally:
        if release is not None:
            release.set()
    return outcome


class TestCancelledBeforeTheWaitStarts:
    def test_cancel_while_the_notification_is_in_flight(
        self, harness: _Harness
    ) -> None:
        client = harness.client
        started = threading.Event()
        release = threading.Event()

        def stuck_channel(**_kwargs: Any) -> str:
            started.set()
            release.wait(timeout=10)
            return "event-1"

        harness.notifier.send_notification.side_effect = stuck_channel

        async def armed() -> None:
            for _ in range(500):
                if started.is_set():
                    return
                await asyncio.sleep(0.01)
            raise AssertionError("the notification never started")

        outcome = asyncio.run(
            _cancel_like_the_mcp_runner(harness, client, armed=armed, release=release)
        )

        assert client.posts == [TASKS_URL, CLOSE_URL]
        assert outcome == ["cancelled"]
        assert harness.waited == []

    def test_cancel_while_the_task_is_being_created(self, harness: _Harness) -> None:
        client = _Client(hold_task_post=True)
        harness.use_client(client)

        async def armed() -> None:
            await asyncio.wait_for(client.task_post_started.wait(), 5)

        outcome = asyncio.run(_cancel_like_the_mcp_runner(harness, client, armed=armed))

        assert client.posts == [TASKS_URL, CLOSE_URL]
        assert outcome == ["cancelled"]
        harness.notifier.send_notification.assert_not_called()


class TestAFailingChannel:
    def test_the_error_is_logged_and_the_task_is_still_waited_for(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        warnings: list[str] = []
        monkeypatch.setattr(
            server.logger,
            "warning",
            lambda message, **_kwargs: warnings.append(message),
        )
        harness.notifier.send_notification.side_effect = RuntimeError("bark is down")

        result = asyncio.run(_collect(harness))

        assert harness.waited == [TASK_ID]
        assert "the answer" in result[0].text
        assert len(warnings) == 1
        assert "bark is down" in warnings[0]
        assert TASK_ID in warnings[0]

    def test_a_failing_config_refresh_is_handled_the_same_way(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        warnings: list[str] = []
        monkeypatch.setattr(
            server.logger,
            "warning",
            lambda message, **_kwargs: warnings.append(message),
        )
        harness.notifier.refresh_config_from_file.side_effect = RuntimeError(
            "config unreadable"
        )

        result = asyncio.run(_collect(harness))

        assert harness.waited == [TASK_ID]
        assert "the answer" in result[0].text
        assert len(warnings) == 1
        harness.notifier.send_notification.assert_not_called()


class TestSourceContract:
    def test_the_handler_sends_through_a_worker_thread(self) -> None:
        source = inspect.getsource(server.interactive_feedback)

        assert "asyncio.to_thread(" in source
        assert "_dispatch_new_task_notification" in source
        assert "send_notification" not in source
        assert "refresh_config_from_file" not in source

    def test_the_cancellation_guard_hands_the_cleanup_to_its_own_task(self) -> None:
        source = inspect.getsource(server.interactive_feedback)

        guard = source[source.index("except asyncio.CancelledError:") :]
        assert "_run_to_completion(" in guard.split("raise")[0]
        assert "_close_orphan_task_best_effort" in guard.split("raise")[0]
