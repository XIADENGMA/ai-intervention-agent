"""The tool description says what a blank ``message`` and an odd option item do.

``interactive_feedback`` treats a blank ``message`` like a missing one, and
``clean_predefined_options`` accepts a ``[label, default]`` pair. The text that the model
reads says the same.
"""

from __future__ import annotations

import asyncio
from typing import Any
from unittest.mock import AsyncMock, MagicMock, patch

import pytest

import ai_intervention_agent.server as server
from ai_intervention_agent.server import mcp
from ai_intervention_agent.server_config import WebUIConfig, clean_predefined_options

_tool = server.interactive_feedback


@pytest.fixture(scope="module")
def properties() -> dict[str, Any]:
    tool = asyncio.run(mcp.get_tool("interactive_feedback"))
    assert tool is not None
    definition = tool.to_mcp_tool().model_dump(
        mode="json", exclude_none=True, by_alias=True
    )
    return definition["inputSchema"]["properties"]


def _flat(text: str) -> str:
    return " ".join(text.split())


def _prompt_sent(message: Any, **aliases: Any) -> str:
    """The ``prompt`` that the tool posts to the Web UI for one call."""
    response = MagicMock()
    response.status_code = 200
    client = MagicMock()
    client.post = AsyncMock(return_value=response)
    config = WebUIConfig(
        host="127.0.0.1", port=8080, timeout=30, max_retries=3, retry_delay=1.0
    )
    with (
        patch(
            "ai_intervention_agent.server_feedback.wait_for_task_completion",
            return_value={"user_input": "ok", "selected_options": [], "images": []},
        ),
        patch(
            "ai_intervention_agent.service_manager.ensure_web_ui_running",
            return_value=None,
        ),
        patch(
            "ai_intervention_agent.service_manager.get_web_ui_config",
            return_value=(config, 120),
        ),
        patch(
            "ai_intervention_agent.service_manager.get_async_client",
            return_value=client,
        ),
        patch(
            "ai_intervention_agent.server_config._generate_task_id",
            return_value="blank-message-task",
        ),
        patch("ai_intervention_agent.server_feedback.NOTIFICATION_AVAILABLE", False),
    ):
        asyncio.run(_tool(message, None, **aliases))
    return client.post.call_args.kwargs["json"]["prompt"]


class TestABlankMessageIsAMissingOne:
    @pytest.mark.parametrize("message", [None, "", "   \n"])
    def test_the_alias_text_is_used(self, message: Any) -> None:
        assert "please review" in _prompt_sent(message, summary="please review")

    def test_a_message_with_text_wins_over_the_alias(self) -> None:
        prompt = _prompt_sent("the real question", summary="please review")
        assert "the real question" in prompt
        assert "please review" not in prompt

    def test_the_descriptions_say_so(self, properties: dict[str, Any]) -> None:
        assert (
            "If omitted or blank, the server falls back to `summary` or `prompt`"
            in _flat(properties["message"]["description"])
        )
        for name in ("summary", "prompt"):
            assert "Used only when `message` is missing or blank." in _flat(
                properties[name]["description"]
            )
            assert (
                "Ignored when `message` is provided"
                not in properties[name]["description"]
            )


class TestAnOptionItemThatIsNotAStringOrAnObject:
    def test_a_label_and_default_pair_is_accepted(self) -> None:
        assert clean_predefined_options([["Apply", True], ("Skip", False)]) == (
            ["Apply", "Skip"],
            [True, False],
        )

    def test_other_items_are_dropped(self) -> None:
        assert clean_predefined_options([5, None, "kept"]) == (["kept"], [False])

    def test_the_description_names_the_pair(self, properties: dict[str, Any]) -> None:
        text = _flat(properties["predefined_options"]["description"])
        assert (
            "Items that are not a string, an object, or a `[label, default]` pair "
            "are silently dropped." in text
        )
