"""R937 回归护栏：工具描述写明倒计时到期时 AI 收到什么（用户决定）。

背景：

R924 定下「AI 推荐、没人动过的选项不是用户的回答」，R936 让贴的图片也算回答。可模型读到的工具
描述只说调用会阻塞到用户提交、倒计时到期或后端超时，没说倒计时到期时返回什么：模型不知道自己
标的 ``default: true`` 在用户没动时不会被当成用户的选择，也不知道收到 resubmit prompt 的意思是
「再调用一次」。

现在工具描述的 Behavior 写明这条规则，``predefined_options`` 的说明在讲 ``default: true`` 的地方
补了半句。读的是客户端拿到的定义（``tool.to_mcp_tool()``）；R873 的规则（英文、不带开发编号、
不提本包源码）由 R873 的模块继续守着。
"""

from __future__ import annotations

import asyncio
from typing import Any

import pytest

from ai_intervention_agent.server import mcp


@pytest.fixture(scope="module")
def definition() -> dict[str, Any]:
    tool = asyncio.run(mcp.get_tool("interactive_feedback"))
    assert tool is not None
    return tool.to_mcp_tool().model_dump(mode="json", exclude_none=True, by_alias=True)


def _flat(text: str) -> str:
    return " ".join(text.split())


def test_the_behaviour_says_what_the_countdown_returns(
    definition: dict[str, Any],
) -> None:
    text = _flat(definition["description"])
    assert "When the countdown expires, what the user left is their answer" in text
    assert (
        "the typed text, the attached images, and the ticked options when they "
        "differ from the ones you marked `default: true`"
    ) in text
    assert "A recommendation the user did not change is not their choice" in text
    assert "resubmit prompt, which means: call this tool again" in text


def test_the_options_parameter_says_it_where_default_true_is_explained(
    definition: dict[str, Any],
) -> None:
    text = _flat(
        definition["inputSchema"]["properties"]["predefined_options"]["description"]
    )
    assert (
        "pre-checked checkbox; when the countdown expires, a recommendation the user "
        "left unchanged is not returned as their choice"
    ) in text
