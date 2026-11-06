"""R939 回归护栏：取消在 HTTP 客户端里丢了，等待也照样结束，后台不留轮询。

背景：

- R905 的真实进程测试（等待中按 Ctrl-C）在全量 CI 里偶发「the child did not exit」。压力复现
  （400 次里 1 次）抓到的现场：主任务停在 ``wait_for_task_completion`` 的 ``finally`` 里等轮询任务
  结束；轮询任务被取消过（cancelling），却已经在下一轮的睡眠里，取消丢了；关闭任务的请求一直
  没发出去。
- 根因：外部取消碰上请求自己的超时时，httpx（经 anyio）抛出 ``ReadTimeout``，而不是
  ``CancelledError``（anyio 4.14.2、httpx 0.28.1、httpcore 1.0.9、Python 3.11：超时设成服务端的
  延迟时，600 次取消里有 6 次变成 ``ReadTimeout``）。``_fetch_result`` 把它当作一次失败的请求吞掉，
  轮询循环只靠取消结束，于是一直转下去，``finally`` 一直等它：只取消一次的等待（``asyncio.run``
  收到 Ctrl-C）进程不退出、任务不关；等待正常超时时工具调用不返回。MCP runner 的 anyio 取消
  在每个 ``await`` 上重来一次，经由 ``await poll_task`` 落到轮询任务上，这条路以前就不受影响，
  最后一个测试是它的对照。

现在等待结束时先 set ``stopping``、叫醒睡着的轮询，再取消两个后台任务；轮询每次请求回来、重启
Web UI 之后都检查 ``stopping``，SSE 每读一行也检查。这里用一个客户端桩模拟丢失的取消：轮询的
第一个请求被取消时抛 ``ReadTimeout``。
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
