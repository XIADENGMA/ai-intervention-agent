"""A blank ``message`` is a parameter error, not a retry request.

The schema and ``ToolError`` text both require a non-empty ``message``. Bad arguments raise
``ToolError`` so the model does not repeat the same call; service failures ask for a retry (see
``tests/test_interactive_feedback_errors.py``).

Whitespace-only input is refused before a task is created, the Web UI is contacted, or counters
move. ``summary`` and ``prompt`` may still supply text when ``message`` is blank. ``validate_input``
keeps returning ``""`` for other callers.
"""

from __future__ import annotations

import asyncio
from typing import Any
from unittest.mock import AsyncMock, MagicMock, patch

import pytest
from fastmcp.exceptions import ToolError

import ai_intervention_agent.server as server
import ai_intervention_agent.server_feedback as server_feedback
from ai_intervention_agent.server_config import WebUIConfig

_TOOL = server.interactive_feedback

# Everything ``str.strip()`` removes counts as blank: ASCII whitespace, a no-break space and the
# ideographic space a Chinese keyboard types.
BLANKS = ["", " ", "   ", "\n", "\t \r\n ", "\u00a0", "\u3000", " \u3000\n\u00a0 "]


def _config() -> WebUIConfig:
    return WebUIConfig(
        host="127.0.0.1", port=8080, timeout=30, max_retries=3, retry_delay=1.0
    )


def _call(message: Any, options: Any = None, **extra: Any) -> Any:
    return asyncio.run(_TOOL(message, options, **extra))


class _Rig:
    """The pieces a call would otherwise reach for, replaced so nothing real is touched."""

    def __init__(self) -> None:
        self.ensure = AsyncMock(return_value=None)
        self.wait = AsyncMock(
            return_value={"user_input": "ok", "selected_options": [], "images": []}
        )
        self.task_id = MagicMock(return_value="r1044-task")
        response = MagicMock()
        response.status_code = 200
        self.client = MagicMock()
        self.client.post = AsyncMock(return_value=response)
        self.get_client = MagicMock(return_value=self.client)

    def __enter__(self) -> _Rig:
        self._patches = [
            patch(
                "ai_intervention_agent.service_manager.ensure_web_ui_running",
                self.ensure,
            ),
            patch(
                "ai_intervention_agent.service_manager.get_web_ui_config",
                return_value=(_config(), 120),
            ),
            patch(
                "ai_intervention_agent.service_manager.get_async_client",
                self.get_client,
            ),
            patch(
                "ai_intervention_agent.server_feedback.wait_for_task_completion",
                self.wait,
            ),
            patch(
                "ai_intervention_agent.server_config._generate_task_id", self.task_id
            ),
            patch(
                "ai_intervention_agent.server_feedback.NOTIFICATION_AVAILABLE", False
            ),
        ]
        for started in self._patches:
            started.start()
        return self

    def __exit__(self, *exc: object) -> None:
        for started in reversed(self._patches):
            started.stop()

    @property
    def posted_prompts(self) -> list[str]:
        return [
            call.kwargs["json"]["prompt"] for call in self.client.post.call_args_list
        ]


# blank message refused as an argument error


def test_every_blank_message_is_an_argument_error() -> None:
    with _Rig():
        for blank in BLANKS:
            with pytest.raises(ToolError) as caught:
                _call(blank)
            assert "Invalid argument" in str(caught.value), repr(blank)


def test_a_blank_message_is_refused_with_options_too() -> None:
    options = ["A", {"label": "B", "default": True}]
    with _Rig():
        for blank in BLANKS:
            with pytest.raises(ToolError):
                _call(blank, options)


def test_the_error_says_what_to_send_instead() -> None:
    with _Rig(), pytest.raises(ToolError) as caught:
        _call("   ")
    text = str(caught.value)
    assert "message" in text
    assert "non-empty" in text
    assert "retry" in text.lower()
    # an argument error, not the retry request a service failure is answered with
    assert "HTTP" not in text
    assert "Web UI" not in text


def test_a_blank_message_does_not_reach_the_web_ui_or_the_counters() -> None:
    before = dict(server_feedback.get_feedback_counters())
    with _Rig() as rig:
        for blank in BLANKS:
            with pytest.raises(ToolError):
                _call(blank)
    assert rig.task_id.call_count == 0
    assert rig.ensure.await_count == 0
    assert rig.get_client.call_count == 0
    assert rig.client.post.await_count == 0
    assert rig.wait.await_count == 0
    assert dict(server_feedback.get_feedback_counters()) == before
    # it never asked the Web UI, so consecutive Web UI failure streak is unchanged
    assert server_feedback._FAILURE_STREAK.count == 0


# what still goes through


def test_summary_or_prompt_stand_in_for_a_blank_message() -> None:
    cases = [
        ("", {"summary": "please review"}, "please review"),
        ("   ", {"prompt": "go on?"}, "go on?"),
        (None, {"summary": "from summary"}, "from summary"),
        ("\u3000", {"summary": "  padded  "}, "padded"),
    ]
    for message, extra, expected in cases:
        with _Rig() as rig:
            result = _call(message, None, **extra)
        assert isinstance(result, list), (message, extra)
        assert rig.posted_prompts == [expected], (message, extra)


def test_blank_aliases_do_not_rescue_a_blank_message() -> None:
    with _Rig() as rig:
        with pytest.raises(ToolError):
            _call("", None, summary="  ", prompt="\n")
    assert rig.client.post.await_count == 0


def test_an_ordinary_message_still_makes_a_task() -> None:
    with _Rig() as rig:
        result = _call("hello", ["A", "B"])
    assert isinstance(result, list)
    assert rig.posted_prompts == ["hello"]
    assert rig.ensure.await_count == 1
    assert rig.wait.await_count == 1


def test_a_message_with_only_a_symbol_is_not_blank() -> None:
    # Not whitespace, so not blank: only ``str.strip()`` emptiness counts.
    for text in ["0", ".", "\u2014", "\U0001f600"]:
        with _Rig() as rig:
            result = _call(text)
        assert isinstance(result, list), repr(text)
        assert rig.posted_prompts == [text.strip()], repr(text)


def test_the_validator_itself_still_returns_an_empty_text() -> None:
    # Other callers and older tests rely on this; the refusal lives in the tool.
    assert server.validate_input("", [])[0] == ""
    assert server.validate_input("   ", ["A"]) == ("", ["A"])
