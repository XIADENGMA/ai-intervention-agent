"""``frontend_countdown`` 为非正整数时须视为关闭（0）：服务端与文档一致。

设置 API 与 ``FeedbackConfig`` 校验须把负数规范化为 0，不能夹成最小正数秒数。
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
