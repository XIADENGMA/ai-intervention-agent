"""R930 回归护栏：``POST /api/tasks`` 和 ``interactive_feedback`` 用同一套规则清理选项。

背景：

CR#10 F-3 定下：同一组选项，从 MCP 路径进来（``interactive_feedback`` 经
``validate_input_with_defaults`` 清理，再以平行数组 POST 给 Web UI），和从 HTTP 路径进来
（调用方直接 ``POST /api/tasks``），必须得到同样的任务。可它的测试只跑 MCP 一侧，HTTP 一侧
一直是另一段代码，两处和 MCP 一侧不一样：

- 空白标签被丢掉，推荐数组却按原来的位置截断、补齐：``[" ", "A", "B"]`` 配
  ``[true, false, false]``（推荐的是那个空白项）存成 ``["A", "B"]`` 配 ``[true, false]``，
  A 成了推荐项；空白项后面的推荐都往前错一位。
- 超过 ``MAX_OPTION_LENGTH`` 的标签原样保存（MCP 一侧截到这个长度并加 ``...``）。用户勾了它，
  旧的 ``/api/submit`` 按 ``MAX_STORED_OPTION_LENGTH`` 把它当成伪造的长串丢掉：回答里没有
  这一项，页面却答「已提交」（R858 修的就是这一种，只是当时只看了 MCP 一侧存下的选项）。

现在两条路径共用 ``clean_predefined_options``：空白标签连同它的推荐一起丢掉，超长标签截断并加
标记，其余规则（去掉首尾空白、推荐值的各种写法）不变。HTTP 一侧对非字符串选项仍然回 400，
调用方没给推荐时仍然不存推荐。
"""

from __future__ import annotations

import inspect
from collections.abc import Iterator
from typing import Any

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent import server_config
from ai_intervention_agent.server_config import (
    MAX_OPTION_LENGTH,
    OPTION_TRUNCATION_MARK,
    validate_input_with_defaults,
)
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_routes import task as task_routes

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
LONG = "L" * (MAX_OPTION_LENGTH + 5)
CUT = "L" * MAX_OPTION_LENGTH + OPTION_TRUNCATION_MARK


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r930", task_id="r930-initial", auto_resubmit_timeout=0, port=19930
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI) -> Iterator[FlaskClient]:
    queue = get_task_queue()
    queue.clear_all_tasks()
    ui.feedback_result = None
    try:
        yield ui.app.test_client()
    finally:
        queue.clear_all_tasks()


def _create(client: FlaskClient, task_id: str, body: dict[str, Any]) -> dict[str, Any]:
    response = client.post(
        "/api/tasks",
        json=dict({"task_id": task_id, "prompt": "p"}, **body),
        environ_base=LOOPBACK,
    )
    assert response.status_code == 200, response.get_json()
    stored = client.get(f"/api/tasks/{task_id}", environ_base=LOOPBACK).get_json()
    assert stored["success"] is True
    return stored["task"]


def _through_mcp(
    labels: list[str], defaults: list[Any]
) -> tuple[list[str], list[bool]]:
    items = [
        {"label": label, "default": defaults[i] if i < len(defaults) else False}
        for i, label in enumerate(labels)
    ]
    _, options, recommended = validate_input_with_defaults("p", items)
    return options, recommended


SAME_INPUT_SAME_TASK = [
    pytest.param([" ", "A", "B"], [True, False, False], id="blank-first-recommended"),
    pytest.param(["A", "", "B"], [False, True, False], id="blank-middle"),
    pytest.param(
        ["A", "\t", "B", " ", "C"], [False, True, False, True, False], id="two-blanks"
    ),
    pytest.param(["  Yes  ", "No"], [False, True], id="padded-label"),
    pytest.param([LONG, "B"], [True, False], id="overlong-label"),
    pytest.param(["A", "B", "C"], [True], id="fewer-defaults"),
    pytest.param(["A"], [False, True], id="more-defaults"),
    pytest.param(["A", "B", "C"], ["yes", 0, "selected"], id="written-defaults"),
    pytest.param(["", " "], [True, True], id="all-blank"),
]


class TestTheHttpPathStoresWhatTheMcpPathStores:
    @pytest.mark.parametrize(("labels", "defaults"), SAME_INPUT_SAME_TASK)
    def test_same_options_same_task(
        self, client: FlaskClient, labels: list[str], defaults: list[Any]
    ) -> None:
        stored = _create(
            client,
            "r930-parity",
            {"predefined_options": labels, "predefined_options_defaults": defaults},
        )
        assert (
            stored["predefined_options"],
            stored["predefined_options_defaults"],
        ) == _through_mcp(labels, defaults)

    def test_a_blank_label_takes_its_recommendation_with_it(
        self, client: FlaskClient
    ) -> None:
        stored = _create(
            client,
            "r930-blank",
            {
                "predefined_options": [" ", "Run the tests", "Roll back"],
                "predefined_options_defaults": [True, False, True],
            },
        )
        assert stored["predefined_options"] == ["Run the tests", "Roll back"]
        assert stored["predefined_options_defaults"] == [False, True]

    def test_without_recommendations_none_are_stored_as_before(
        self, client: FlaskClient
    ) -> None:
        stored = _create(client, "r930-plain", {"predefined_options": [" A ", "", "B"]})
        assert stored["predefined_options"] == ["A", "B"]
        assert stored["predefined_options_defaults"] is None

    def test_a_non_string_option_is_still_refused(self, client: FlaskClient) -> None:
        response = client.post(
            "/api/tasks",
            json={"task_id": "r930-bad", "prompt": "p", "predefined_options": ["A", 3]},
            environ_base=LOOPBACK,
        )
        assert response.status_code == 400


class TestATickOnACutLabelComesBack:
    def test_the_old_submit_route_keeps_a_tick_on_a_label_the_http_path_cut(
        self, client: FlaskClient
    ) -> None:
        stored = _create(client, "r930-long", {"predefined_options": [LONG, "short"]})
        assert stored["predefined_options"] == [CUT, "short"]
        response = client.post(
            "/api/submit",
            json={
                "feedback_text": "",
                "selected_options": stored["predefined_options"],
            },
            environ_base=LOOPBACK,
        )
        assert response.status_code == 200
        task = get_task_queue().get_task("r930-long")
        assert task is not None and task.result is not None
        assert task.result["selected_options"] == [CUT, "short"]


class TestOneRuleInOnePlace:
    def test_both_paths_call_the_shared_cleaner(self) -> None:
        mcp = inspect.getsource(server_config.validate_input_with_defaults)
        http = inspect.getsource(task_routes)
        assert "clean_predefined_options(" in mcp
        assert "clean_predefined_options(" in http

    def test_the_http_path_no_longer_pads_or_cuts_recommendations_by_itself(
        self,
    ) -> None:
        http = inspect.getsource(task_routes)
        assert "normalized_defaults += [False]" not in http
        assert "normalized_defaults[:n]" not in http
