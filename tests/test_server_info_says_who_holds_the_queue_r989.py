"""R989 回归护栏：``aiia://server/info`` 说清楚任务队列在哪个进程，并给出它的任务数。

背景：服务信息报的是 MCP 进程自己的任务队列单例。这个进程从不建队列，真正的队列在 Web UI 子进程里，
于是 ``task_queue`` 永远是 ``{"initialized": false}``，排查问题的人（或 agent）会以为队列没在运行。
用户选定（20A）：``held_by`` 写明是 ``web_ui`` 还是 ``this_process``；队列在 Web UI 而 Web UI 在线时，
用它 ``GET /api/tasks`` 的 ``stats`` 给出 ``total`` / ``pending`` / ``active``（1 秒超时，问不到就写
``probe_error``）；队列就在本进程时照旧从本地读数。

测试的 ``conftest`` 同时让服务信息不去碰开发者自己可能开着的 Web UI（测试配置用 8080）：用例没有
替换 ``server.is_web_service_running`` 时当它不在线，这里也检查这一点。
"""

from __future__ import annotations

import unittest
from types import SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

import ai_intervention_agent.server as server
import ai_intervention_agent.task_queue_singleton as tq_singleton


class _Client:
    def __init__(self, response: Any = None, error: Exception | None = None) -> None:
        self.response = response
        self.error = error
        self.calls: list[tuple[str, float]] = []

    def get(self, url: str, timeout: float) -> Any:
        self.calls.append((url, timeout))
        if self.error is not None:
            raise self.error
        return self.response


def _response(status: int, body: Any) -> Any:
    return SimpleNamespace(status_code=status, json=lambda: body)


def _task_queue(client: _Client, running: bool) -> dict[str, Any]:
    with (
        patch.object(server, "is_web_service_running", return_value=running),
        patch.object(server, "create_http_session", return_value=client),
        patch.object(tq_singleton, "_global_task_queue", None),
    ):
        return cast(dict[str, Any], server.server_info_resource()["task_queue"])


class TestTheQueueInTheWebUi(unittest.TestCase):
    def test_its_counts_come_from_the_web_ui(self) -> None:
        stats = {"total": 3, "pending": 2, "active": 1, "completed": 0, "max": 10}
        client = _Client(_response(200, {"success": True, "tasks": [], "stats": stats}))
        block = _task_queue(client, running=True)
        self.assertEqual(
            block, {"held_by": "web_ui", "total": 3, "pending": 2, "active": 1}
        )
        self.assertEqual(len(client.calls), 1)
        url, timeout = client.calls[0]
        self.assertTrue(url.endswith("/api/tasks"))
        self.assertEqual(timeout, 1.0)

    def test_a_web_ui_that_is_down_is_not_asked(self) -> None:
        client = _Client(_response(200, {}))
        self.assertEqual(_task_queue(client, running=False), {"held_by": "web_ui"})
        self.assertEqual(client.calls, [])

    def test_what_goes_wrong_is_said(self) -> None:
        cases = {
            "refused": (
                _Client(error=ConnectionError("refused")),
                "ConnectionError: refused",
            ),
            "status": (_Client(_response(503, {})), "HTTP 503"),
            "no stats": (
                _Client(_response(200, {"success": True})),
                "no task counts in the answer",
            ),
        }
        for name, (client, error) in cases.items():
            with self.subTest(case=name):
                self.assertEqual(
                    _task_queue(client, running=True),
                    {"held_by": "web_ui", "probe_error": error},
                )


class TestTheQueueInThisProcess(unittest.TestCase):
    def test_its_counts_are_read_here(self) -> None:
        queue = SimpleNamespace(
            get_task_count=lambda: {
                "total": 2,
                "pending": 1,
                "active": 1,
                "completed": 0,
            }
        )
        client = _Client(_response(200, {}))
        with (
            patch.object(server, "is_web_service_running", return_value=True),
            patch.object(server, "create_http_session", return_value=client),
            patch.object(tq_singleton, "_global_task_queue", queue),
        ):
            block = cast(dict[str, Any], server.server_info_resource()["task_queue"])
        self.assertEqual(
            block, {"held_by": "this_process", "total": 2, "pending": 1, "active": 1}
        )
        self.assertEqual(client.calls, [])


class TestTheTestsLeaveARealWebUiAlone(unittest.TestCase):
    def test_without_a_stub_the_web_ui_counts_as_down_and_is_not_probed(self) -> None:
        lookups: list[Any] = []

        def lookup(*args: Any, **kwargs: Any) -> Any:
            lookups.append(args)
            raise OSError("the real port was probed")

        with patch(
            "ai_intervention_agent.service_manager.socket.getaddrinfo",
            side_effect=lookup,
        ):
            self.assertFalse(server._web_ui_up("127.0.0.1", 8080))
            info = server.server_info_resource()
        self.assertIs(cast(dict[str, Any], info["web_ui"])["running"], False)
        self.assertEqual(lookups, [])


if __name__ == "__main__":
    unittest.main()
