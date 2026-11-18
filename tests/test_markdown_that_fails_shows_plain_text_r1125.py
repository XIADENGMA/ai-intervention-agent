"""A message that the Markdown library cannot render shows as plain text.

Deeply nested lists make the library raise ``RecursionError``. For a message under 2,000
characters the render runs in the server process, and the error reached the route. The two
task branches of ``/api/config`` have no ``try``, so the whole request ended with a 500 and
the page and the panel could not show the question at all. ``render_markdown`` now never
raises for an error of the library: it returns the plain-text form and keeps it in the cache.

A new release can render such a list. The tests therefore make the library raise on this text
themselves. One test checks the installed release and skips when it renders the list.
"""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, patch

import markdown
import pytest

from ai_intervention_agent import web_ui
from ai_intervention_agent import web_ui_markdown_sandbox as sandbox
from ai_intervention_agent.web_ui import WebFeedbackUI, _render_plain_text_fallback
from tests.conftest import put_stand_in_markdown

# 1,980 characters: under the limit for the child process, deep enough to raise RecursionError
NESTED = "1. " * 660
LOCAL = {"REMOTE_ADDR": "127.0.0.1"}
REAL_CONVERT = markdown.Markdown.convert


@pytest.fixture(autouse=True)
def _the_library_fails_on_the_nested_list(monkeypatch: pytest.MonkeyPatch) -> None:
    """``convert`` raises ``RecursionError`` on ``NESTED``, whatever release is installed."""

    def convert(self: markdown.Markdown, source: str) -> str:
        if source == NESTED:
            raise RecursionError("maximum recursion depth exceeded")
        return REAL_CONVERT(self, source)

    monkeypatch.setattr(markdown.Markdown, "convert", convert)


@pytest.fixture
def ui(monkeypatch: pytest.MonkeyPatch) -> WebFeedbackUI:
    instance = WebFeedbackUI(prompt="r1125", task_id="r1125", port=19925)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    monkeypatch.setattr(instance, "md", None)
    monkeypatch.setattr(instance, "_md_cache", {})
    return instance


def _task(prompt: str) -> SimpleNamespace:
    return SimpleNamespace(
        task_id="r1125-task",
        status="active",
        prompt=prompt,
        predefined_options=[],
        predefined_options_defaults=[],
        auto_resubmit_timeout=120,
        created_at=datetime(2026, 1, 1),
        get_remaining_time=lambda: 100,
    )


@contextmanager
def _queue(
    *, active: SimpleNamespace | None = None, first: SimpleNamespace | None = None
) -> Iterator[MagicMock]:
    queue = MagicMock()
    queue.get_active_task.return_value = active
    queue.get_first_incomplete_task.return_value = first
    queue.has_tasks.return_value = active is not None or first is not None
    with patch("ai_intervention_agent.web_ui.get_task_queue", return_value=queue):
        yield queue


def _raising(error: BaseException) -> Any:
    def convert(*args: Any, **kwargs: Any) -> str:
        raise error

    return convert


class TestTheInstalledRelease:
    def test_the_nested_list_stays_in_the_server_process(self) -> None:
        assert not sandbox.needs_sandbox(NESTED)

    def test_the_nested_list_is_an_error_of_the_installed_release(self) -> None:
        converter = markdown.Markdown(
            extensions=web_ui._MD_EXTENSIONS,
            extension_configs=web_ui._MD_EXTENSION_CONFIGS,
        )

        try:
            REAL_CONVERT(converter, NESTED)
        except RecursionError:
            return
        pytest.skip("this release of the library renders the nested list")


class TestTheRenderNeverRaisesForALibraryError:
    def test_a_nested_list_shows_as_plain_text(self, ui: WebFeedbackUI) -> None:
        assert ui.render_markdown(NESTED) == _render_plain_text_fallback(NESTED)

    @pytest.mark.parametrize(
        "error",
        [RecursionError("deep"), MemoryError(), ValueError("odd"), RuntimeError("x")],
        ids=["recursion", "memory", "value", "runtime"],
    )
    def test_any_error_of_the_library_shows_plain_text(
        self, ui: WebFeedbackUI, error: Exception
    ) -> None:
        ui.render_markdown("# warm up")
        assert ui.md is not None
        ui.md.convert = _raising(error)

        assert ui.render_markdown("# a heading") == _render_plain_text_fallback(
            "# a heading"
        )

    def test_an_error_while_resetting_is_also_caught(self, ui: WebFeedbackUI) -> None:
        ui.render_markdown("# warm up")
        assert ui.md is not None
        ui.md.reset = _raising(RuntimeError("broken state"))

        assert ui.render_markdown("# again") == _render_plain_text_fallback("# again")

    @pytest.mark.parametrize("error", [KeyboardInterrupt(), SystemExit(1)])
    def test_an_interrupt_is_not_swallowed(
        self, ui: WebFeedbackUI, error: BaseException
    ) -> None:
        ui.render_markdown("# warm up")
        assert ui.md is not None
        ui.md.convert = _raising(error)

        with pytest.raises(type(error)):
            ui.render_markdown("# a heading")

    def test_the_instance_is_dropped_and_the_next_message_renders_normally(
        self, ui: WebFeedbackUI
    ) -> None:
        ui.render_markdown(NESTED)
        assert ui.md is None

        out = ui.render_markdown("# fine\n\n**bold**")

        assert out.startswith("<h1") and "<strong>bold</strong>" in out
        assert ui.md is not None

    def test_a_working_render_keeps_its_instance(self, ui: WebFeedbackUI) -> None:
        ui.render_markdown("# one")
        first = ui.md
        ui.render_markdown("# two")

        assert first is not None and ui.md is first

    def test_the_plain_text_is_cached_so_the_error_is_met_once(
        self, ui: WebFeedbackUI
    ) -> None:
        with patch.object(web_ui.logger, "warning") as warning:
            first = ui.render_markdown(NESTED)
            second = ui.render_markdown(NESTED)

        assert first is second
        assert ui._md_cache == {NESTED: first}
        assert warning.call_count == 1

    def test_the_log_line_names_the_error_class_and_the_length_only(
        self, ui: WebFeedbackUI
    ) -> None:
        text = "s3cr3t-text " + NESTED[: -len("s3cr3t-text ")]
        with patch.object(web_ui.logger, "warning") as warning:
            ui.render_markdown("1. " * 660)
            ui.md = None
            ui.render_markdown("# warm up")
            assert ui.md is not None
            ui.md.convert = _raising(ValueError("the text is s3cr3t-text"))
            ui.render_markdown(text)

        lines = [str(call.args[0]) for call in warning.call_args_list]
        assert lines[0] == "1980 字符的消息渲染出错（RecursionError），改用纯文本显示"
        assert (
            lines[1] == f"{len(text)} 字符的消息渲染出错（ValueError），改用纯文本显示"
        )
        assert all("s3cr3t-text" not in line for line in lines)

    def test_the_child_process_path_gives_the_same_answer_for_the_same_error(
        self, ui: WebFeedbackUI, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        put_stand_in_markdown(tmp_path, monkeypatch, "raise RecursionError('too deep')")
        # the same shape, long enough to go to the child process
        text = "1. " * 800
        assert sandbox.needs_sandbox(text)

        assert ui.render_markdown(text) == _render_plain_text_fallback(text)


class TestThroughTheRoutes:
    def test_the_active_task_of_the_config_route_is_answered(
        self, ui: WebFeedbackUI
    ) -> None:
        with _queue(active=_task(NESTED)):
            resp = ui.app.test_client().get("/api/config", environ_base=LOCAL)

        body = resp.get_json()
        assert resp.status_code == 200
        assert body["prompt"] == NESTED
        assert body["prompt_html"] == _render_plain_text_fallback(NESTED)
        assert body["task_id"] == "r1125-task"

    def test_the_first_waiting_task_of_the_config_route_is_answered(
        self, ui: WebFeedbackUI
    ) -> None:
        with _queue(first=_task(NESTED)):
            resp = ui.app.test_client().get("/api/config", environ_base=LOCAL)

        body = resp.get_json()
        assert resp.status_code == 200
        assert body["prompt"] == NESTED
        assert body["prompt_html"] == _render_plain_text_fallback(NESTED)

    def test_the_single_prompt_of_the_config_route_is_answered(
        self, ui: WebFeedbackUI
    ) -> None:
        ui.current_prompt = NESTED
        ui.has_content = True
        with _queue():
            resp = ui.app.test_client().get("/api/config", environ_base=LOCAL)

        body = resp.get_json()
        assert resp.status_code == 200
        assert body["prompt_html"] == _render_plain_text_fallback(NESTED)

    def test_the_update_route_answers_with_the_plain_text(
        self, ui: WebFeedbackUI
    ) -> None:
        resp = ui.app.test_client().post(
            "/api/update", json={"prompt": NESTED}, environ_base=LOCAL
        )

        body = resp.get_json()
        assert resp.status_code == 200
        assert body["prompt_html"] == _render_plain_text_fallback(NESTED)

    def test_the_page_that_asks_for_no_html_is_unchanged(
        self, ui: WebFeedbackUI
    ) -> None:
        with _queue(active=_task(NESTED)):
            resp = ui.app.test_client().get("/api/config?html=0", environ_base=LOCAL)

        body = resp.get_json()
        assert resp.status_code == 200
        assert body["prompt_html"] == ""
        assert ui.md is None
