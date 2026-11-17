"""丢失的 HTTP 取消仍须结束等待，后台不留轮询。

取消与请求超时叠加时 httpx 可能抛 ``ReadTimeout`` 而非 ``CancelledError``，轮询会一直转。
契约：``stopping`` 标志、唤醒睡眠中的轮询、取消后台任务；轮询与 SSE 循环检查 ``stopping``。
"""

from __future__ import annotations

import asyncio
from typing import Any

import anyio
import httpx
import pytest

from ai_intervention_agent import server_config, server_feedback
from tests.test_shutdown_closes_waiting_tasks_r905 import (
    TASK,
    AsyncClientStub,
    _use,
    web_ui_stub,  # noqa: F401  (fixture)
)


class CancellationComesBackAsATimeout(AsyncClientStub):
    """The first poll waits for an answer; cancelled, it raises what httpx raises when the
    cancellation meets the request's own timeout."""

    def __init__(self) -> None:
        super().__init__()
        self.gets = 0
        self.first_poll_waiting = asyncio.Event()

    async def get(self, url: str, **kwargs: Any) -> httpx.Response:
        self.gets += 1
        if self.gets == 1:
            self.first_poll_waiting.set()
            try:
                await asyncio.Event().wait()
            except asyncio.CancelledError:
                raise httpx.ReadTimeout(
                    "the cancellation came back as a timeout"
                ) from None
        return await super().get(url, **kwargs)


@pytest.fixture
def fast_polls(monkeypatch: pytest.MonkeyPatch) -> None:
    # no event stream in these tests, so the poll runs at the fast cadence
    monkeypatch.setattr(server_feedback, "_POLL_INTERVAL_FAST_S", 0.05)


pytestmark = pytest.mark.usefixtures("web_ui_stub", "fast_polls")


def _closed(client: AsyncClientStub) -> bool:
    return any(url.endswith("/close") for url in client.posts)


def test_a_wait_cancelled_while_a_poll_is_in_flight_still_ends(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = CancellationComesBackAsATimeout()
    _use(monkeypatch, client)

    async def scenario() -> dict[str, Any]:
        waiting = asyncio.create_task(
            server_feedback.wait_for_task_completion(TASK, timeout=60)
        )
        await client.first_poll_waiting.wait()
        waiting.cancel()
        done, _ = await asyncio.wait({waiting}, timeout=5)
        polls_at_the_end = client.gets
        await asyncio.sleep(0.3)  # six poll intervals
        return {
            "ended": waiting in done,
            "cancelled": waiting in done and waiting.cancelled(),
            "closed": _closed(client),
            "polls_after_the_end": client.gets - polls_at_the_end,
        }

    assert asyncio.run(scenario()) == {
        "ended": True,
        "cancelled": True,
        "closed": True,
        "polls_after_the_end": 0,
    }


def test_a_wait_that_times_out_while_a_poll_is_in_flight_still_returns(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = CancellationComesBackAsATimeout()
    _use(monkeypatch, client)

    async def scenario() -> dict[str, Any]:
        waiting = asyncio.create_task(
            server_feedback.wait_for_task_completion(TASK, timeout=1)
        )
        done, _ = await asyncio.wait({waiting}, timeout=6)
        polls_at_the_end = client.gets
        await asyncio.sleep(0.3)
        return {
            "returned": waiting in done
            and not waiting.cancelled()
            and waiting.exception() is None,
            "result": waiting.result() if waiting in done else None,
            "polls_after_the_end": client.gets - polls_at_the_end,
        }

    outcome = asyncio.run(scenario())

    assert outcome["returned"] is True
    assert outcome["result"] == server_config._make_resubmit_response(as_mcp=False)
    assert outcome["polls_after_the_end"] == 0


def test_an_anyio_cancel_leaves_no_poller_behind(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Control: the MCP runner cancels the scope of the call again at every await; while the call
    waits in ``await poll_task`` that cancellation reaches the poll as well, so the poll never
    stayed behind there."""
    client = CancellationComesBackAsATimeout()
    _use(monkeypatch, client)

    async def scenario() -> int:
        async with anyio.create_task_group() as group:
            group.start_soon(server_feedback.wait_for_task_completion, TASK, 60)
            await client.first_poll_waiting.wait()
            group.cancel_scope.cancel()
        polls_at_the_end = client.gets
        await asyncio.sleep(0.3)
        return client.gets - polls_at_the_end

    assert asyncio.run(scenario()) == 0
