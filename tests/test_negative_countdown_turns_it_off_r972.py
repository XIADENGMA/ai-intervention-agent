"""R972 回归护栏：倒计时填了负数，就是关闭倒计时——服务端和两个前端说法一致。

背景：配置参考和 MCP 工具文档都写着“``frontend_countdown`` 为 0（或任何非正整数）时关闭”。读配置时
确实如此（``SECTION_MODELS`` 的校验把负数存成 0），任务队列也一样；可从设置里改时不是：网页的
``_normalizeFeedbackCountdown``（R946）、面板的 ``normalizeFeedbackCountdown``（R900）、
``/api/update-feedback-config`` 和 ``FeedbackConfig`` 的校验器都只把 0 当关闭，-5 被夹成 10 秒——
想关掉倒计时的人得到的是一个 10 秒就自动提交的倒计时。按用户的决定（5A），现在四处都把不是正数的值
当作 0。两个前端的规则由 R946 / R900 的模块锁定（负数一行已改为 0）；这个模块锁服务端的两处。
"""

from __future__ import annotations

from collections.abc import Iterator
from unittest.mock import patch

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent.server_config import FeedbackConfig
from ai_intervention_agent.web_ui import WebFeedbackUI

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}


@pytest.fixture
def client() -> Iterator[FlaskClient]:
    ui = WebFeedbackUI(prompt="r972", task_id="r972", port=19972)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    yield ui.app.test_client()


def _saved_countdown(client: FlaskClient, value: object) -> object:
    with patch("ai_intervention_agent.web_ui_routes.notification.get_config") as cfg:
        cfg.return_value.get_section.return_value = {}
        resp = client.post(
            "/api/update-feedback-config",
            json={"frontend_countdown": value},
            environ_overrides=LOOPBACK,
        )
        assert resp.status_code == 200, resp.get_data(as_text=True)[:200]
        (section, values), _ = cfg.return_value.update_section.call_args
    assert section == "feedback"
    return values["frontend_countdown"]


@pytest.mark.parametrize("value", [-5, -1, -3600, "-5", 0])
def test_a_value_that_is_not_positive_is_saved_as_off(
    client: FlaskClient, value: object
) -> None:
    assert _saved_countdown(client, value) == 0


@pytest.mark.parametrize(("value", "kept"), [(5, 10), (45, 45), (99999, 3600)])
def test_a_positive_value_is_still_held_to_the_range(
    client: FlaskClient, value: int, kept: int
) -> None:
    assert _saved_countdown(client, value) == kept


@pytest.mark.parametrize("value", [-5, -1, 0])
def test_the_config_model_turns_it_off_too(value: int) -> None:
    assert (
        FeedbackConfig(
            timeout=600,
            auto_resubmit_timeout=value,
            resubmit_prompt="p",
            prompt_suffix="",
        ).auto_resubmit_timeout
        == 0
    )


def test_a_positive_value_in_the_model_is_held_to_the_range() -> None:
    assert (
        FeedbackConfig(
            timeout=600, auto_resubmit_timeout=5, resubmit_prompt="p", prompt_suffix=""
        ).auto_resubmit_timeout
        == 10
    )
