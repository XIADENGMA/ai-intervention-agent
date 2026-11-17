"""MCP 工具描述写明倒计时到期时的返回值（用户未改选项不算作答；须说明 resubmit 语义）。

断言 ``tool.to_mcp_tool()`` 文案含 Behavior 与 ``default: true`` 说明。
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
