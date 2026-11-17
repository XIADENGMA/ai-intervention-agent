"""任务超时与 409 冲突不应记 ERROR。

超时是常态（会返回 resubmit 提示）；队列满或重复 ID 的 409 是调用方冲突。
``EnhancedLogger`` 不向 root 传播，测试里替换模块 ``logger`` 检查级别。
"""

from __future__ import annotations

import asyncio
from collections.abc import Iterator
from typing import Any
from unittest.mock import AsyncMock, MagicMock, patch

import pytest
from flask.testing import FlaskClient

import ai_intervention_agent.server_feedback as server_feedback
import ai_intervention_agent.web_ui_routes.task as task_routes
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}


def _web_ui_config() -> Any:
    from ai_intervention_agent.service_manager import WebUIConfig

    return WebUIConfig(
        host="127.0.0.1",
        port=8092,
        language="auto",
        timeout=5,
        max_retries=0,
        retry_delay=0.1,
        external_base_url="",
    )


def _client_that_never_gets_an_answer() -> MagicMock:
    response = MagicMock()
    response.status_code = 200
    response.json.return_value = {
        "success": True,
        "task": {"status": "active", "remaining_time": 0},
    }
    client = MagicMock()
    client.get = AsyncMock(return_value=response)
    client.post = AsyncMock()
    client.stream = MagicMock(side_effect=RuntimeError("no stream in this test"))
    client.is_closed = False
    return client


def _messages(method: MagicMock) -> list[str]:
    return [str(call.args[0]) for call in method.call_args_list if call.args]


def test_a_question_nobody_answered_in_time_is_info_not_an_error() -> None:
    with (
        patch(
            "ai_intervention_agent.service_manager.get_web_ui_config",
            return_value=(_web_ui_config(), 60),
        ),
        patch(
            "ai_intervention_agent.service_manager.get_async_client",
            return_value=_client_that_never_gets_an_answer(),
        ),
        patch("ai_intervention_agent.server_config.BACKEND_MIN", 1),
        patch.object(server_feedback, "_POLL_INTERVAL_FAST_S", 0.05),
        patch.object(server_feedback, "_FETCH_RETRY_BACKOFF_S", (0.0,)),
        patch.object(server_feedback, "logger") as logger,
    ):
        result = asyncio.run(
            server_feedback.wait_for_task_completion("t-r935", timeout=1)
        )

    assert "text" in result
    assert _messages(logger.error) == []
    unanswered = [m for m in _messages(logger.info) if "没有得到回答" in m]
    assert len(unanswered) == 1
    assert "t-r935" in unanswered[0]


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r935", task_id="r935-initial", auto_resubmit_timeout=0, port=19935
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI) -> Iterator[FlaskClient]:
    queue = get_task_queue()
    queue.clear_all_tasks()
    try:
        yield ui.app.test_client()
    finally:
        queue.clear_all_tasks()


def test_a_refused_task_is_a_warning_not_an_error(client: FlaskClient) -> None:
    body = {"task_id": "r935-dup", "prompt": "p"}
    assert (
        client.post("/api/tasks", json=body, environ_base=LOOPBACK).status_code == 200
    )

    with patch.object(task_routes, "logger") as logger:
        response = client.post("/api/tasks", json=body, environ_base=LOOPBACK)

    assert response.status_code == 409
    assert _messages(logger.error) == []
    refused = [m for m in _messages(logger.warning) if "添加任务失败" in m]
    assert refused == ["添加任务失败（任务队列已满或任务ID重复）: r935-dup"]
