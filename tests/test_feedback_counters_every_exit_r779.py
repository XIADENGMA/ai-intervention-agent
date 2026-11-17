"""``interactive_feedback`` 每个返回出口恰好计入 ``completed_total`` 或 ``failed_total`` 一次。

含 ``created_total == completed_total + failed_total``；建任务 POST 非 200 也必须计 failed（矩阵 A–G）。
"""

from __future__ import annotations

import asyncio
from typing import Any
from unittest.mock import MagicMock

import httpx
import pytest

import ai_intervention_agent.server_feedback as server
from tests.test_notification_off_event_loop_r776 import _Client, _Harness


class _RejectingClient(_Client):
    """建任务的 POST 得到给定的 HTTP 状态码；close 照常成功。"""

    def __init__(self, status_code: int) -> None:
        super().__init__()
        self._status_code = status_code

    async def post(self, url: str, **_kwargs: Any) -> MagicMock:
        await asyncio.sleep(0)
        self.posts.append(url)
        if url.endswith("/close"):
            return MagicMock(status_code=200)
        response = MagicMock(status_code=self._status_code)
        response.json.return_value = {"success": False, "error": "rejected"}
        return response


class _UnreachableClient(_Client):
    async def post(self, url: str, **_kwargs: Any) -> MagicMock:
        await asyncio.sleep(0)
        self.posts.append(url)
        raise httpx.ConnectError("no route to the Web UI")


@pytest.fixture
def harness(monkeypatch: pytest.MonkeyPatch) -> _Harness:
    server.reset_feedback_counters_for_testing()
    return _Harness(monkeypatch)


def _counts() -> dict[str, int]:
    return server.get_feedback_counters()


def _call(harness: _Harness) -> list[Any]:
    async def run() -> list[Any]:
        return await harness.call()

    return asyncio.run(run())


def _wait_returns(monkeypatch: pytest.MonkeyPatch, result: dict[str, Any]) -> None:
    async def wait(_task_id: str, **_kwargs: Any) -> dict[str, Any]:
        return result

    monkeypatch.setattr(server, "wait_for_task_completion", wait)


class TestEveryReturningExitIsCountedOnce:
    def test_an_answered_call_is_completed(self, harness: _Harness) -> None:
        _call(harness)

        assert _counts() == {
            "created_total": 1,
            "completed_total": 1,
            "failed_total": 0,
        }

    @pytest.mark.parametrize("status_code", [400, 409, 429, 500])
    def test_a_rejected_task_post_is_failed(
        self, harness: _Harness, status_code: int
    ) -> None:
        harness.use_client(_RejectingClient(status_code))

        _call(harness)

        assert _counts() == {
            "created_total": 1,
            "completed_total": 0,
            "failed_total": 1,
        }

    def test_an_unreachable_web_ui_is_failed(self, harness: _Harness) -> None:
        harness.use_client(_UnreachableClient())

        _call(harness)

        assert _counts() == {
            "created_total": 1,
            "completed_total": 0,
            "failed_total": 1,
        }

    def test_a_wait_error_is_failed(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        _wait_returns(monkeypatch, {"error": "the Web UI went away"})

        _call(harness)

        assert _counts() == {
            "created_total": 1,
            "completed_total": 0,
            "failed_total": 1,
        }

    def test_a_wait_timeout_is_failed(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        _wait_returns(monkeypatch, {"text": "please call interactive_feedback again"})

        _call(harness)

        assert _counts() == {
            "created_total": 1,
            "completed_total": 0,
            "failed_total": 1,
        }

    def test_an_unexpected_exception_is_failed(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        async def explode(*_args: Any, **_kwargs: Any) -> None:
            raise RuntimeError("could not start the Web UI")

        monkeypatch.setattr(server.service_manager, "ensure_web_ui_running", explode)

        _call(harness)

        assert _counts() == {
            "created_total": 1,
            "completed_total": 0,
            "failed_total": 1,
        }

    def test_created_always_equals_completed_plus_failed(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        outcomes: list[Any] = [
            lambda: None,
            lambda: harness.use_client(_RejectingClient(409)),
            lambda: harness.use_client(_RejectingClient(429)),
            lambda: harness.use_client(_UnreachableClient()),
            lambda: (
                harness.use_client(_Client()),
                _wait_returns(monkeypatch, {"error": "gone"}),
            ),
            lambda: _wait_returns(monkeypatch, {"text": "again"}),
        ]

        for arrange in outcomes:
            arrange()
            _call(harness)

        counts = _counts()
        assert counts["created_total"] == len(outcomes)
        assert counts["created_total"] == (
            counts["completed_total"] + counts["failed_total"]
        ), counts
