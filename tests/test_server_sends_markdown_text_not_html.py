"""The server sends the message as Markdown text. The page and the VS Code panel render it.

``prompt`` holds the text the agent wrote. ``prompt_html`` is deprecated: it stays in every answer
as an empty string, so an old VS Code extension keeps working (it renders the text itself when the
HTML is empty). The ``?html=`` parameter of ``GET /api/config`` is gone, and the server no longer
has a Markdown renderer or the libraries for one.
"""

from __future__ import annotations

import importlib.util
import re
import tomllib
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI

REPO_ROOT = Path(__file__).resolve().parent.parent
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
MARKDOWN = "# Title\n\n- [x] done\n\n```python\nprint(1)\n```\n\n<b>raw</b>"


@pytest.fixture
def ui() -> Iterator[WebFeedbackUI]:
    with pytest.MonkeyPatch.context() as env:
        env.setenv("AI_AGENT_ENABLE_SWAGGER", "1")
        instance = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19873)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    queue = get_task_queue()
    queue.clear_all_tasks()
    try:
        yield instance
    finally:
        queue.clear_all_tasks()


@pytest.fixture
def client(ui: WebFeedbackUI) -> FlaskClient:
    return ui.app.test_client()


def config(client: FlaskClient, query: str = "") -> dict[str, Any]:
    response = client.get(f"/api/config{query}", environ_base=LOOPBACK)
    body = response.get_json()
    assert isinstance(body, dict)
    return body


def post_task(client: FlaskClient, task_id: str, prompt: str) -> None:
    response = client.post(
        "/api/tasks",
        json={"task_id": task_id, "prompt": prompt},
        environ_base=LOOPBACK,
    )
    assert response.status_code == 200, response.get_data(as_text=True)


class TestEveryAnswerOfTheConfigRouteHasNoHtml:
    def test_the_first_open_task_is_sent_as_text_when_none_is_active(
        self, client: FlaskClient
    ) -> None:
        post_task(client, "first", MARKDOWN)
        # a task is active as soon as it is posted; without one, the route picks the first open task
        with patch.object(get_task_queue(), "get_active_task", return_value=None):
            body = config(client)
        assert body["task_id"] == "first"
        assert body["prompt"] == MARKDOWN
        assert body["prompt_html"] == ""

    def test_the_active_task_is_sent_as_text(self, client: FlaskClient) -> None:
        post_task(client, "active", MARKDOWN)
        config(client)  # the first call makes the task active
        body = config(client)
        assert body["task_id"] == "active"
        assert body["prompt"] == MARKDOWN
        assert body["prompt_html"] == ""

    def test_the_single_task_page_is_sent_as_text(self, ui: WebFeedbackUI) -> None:
        queue = MagicMock()
        queue.get_active_task.return_value = None
        queue.get_first_incomplete_task.return_value = None
        queue.has_tasks.return_value = False
        ui.has_content = True
        ui.current_prompt = MARKDOWN
        ui.current_options = []
        ui.current_task_id = None
        with patch("ai_intervention_agent.web_ui.get_task_queue", return_value=queue):
            body = config(ui.app.test_client())
        assert body["prompt"] == MARKDOWN
        assert body["prompt_html"] == ""

    def test_the_answer_when_every_task_is_done_has_no_html(
        self, ui: WebFeedbackUI
    ) -> None:
        queue = MagicMock()
        queue.get_active_task.return_value = None
        queue.get_first_incomplete_task.return_value = None
        queue.has_tasks.return_value = True
        with patch("ai_intervention_agent.web_ui.get_task_queue", return_value=queue):
            body = config(ui.app.test_client())
        assert body["has_content"] is False
        assert body["prompt_html"] == ""

    def test_the_error_answer_has_no_html(self, ui: WebFeedbackUI) -> None:
        with patch(
            "ai_intervention_agent.web_ui.get_task_queue",
            side_effect=RuntimeError("boom"),
        ):
            response = ui.app.test_client().get("/api/config", environ_base=LOOPBACK)
        assert response.status_code == 500
        assert response.get_json()["prompt_html"] == ""

    @pytest.mark.parametrize("query", ["?html=1", "?html=0", "?html=true"])
    def test_the_html_parameter_changes_nothing(
        self, client: FlaskClient, query: str
    ) -> None:
        post_task(client, "param", MARKDOWN)
        body = config(client, query)
        assert body["prompt"] == MARKDOWN
        assert body["prompt_html"] == ""


class TestTheUpdateRouteHasNoHtml:
    def test_the_answer_carries_the_text_and_an_empty_html_string(
        self, client: FlaskClient
    ) -> None:
        response = client.post(
            "/api/update",
            json={"prompt": MARKDOWN, "task_id": "u1"},
            environ_base=LOOPBACK,
        )
        assert response.status_code == 200
        body = response.get_json()
        assert body["prompt"] == MARKDOWN
        assert body["prompt_html"] == ""
        assert body["has_content"] is True

    def test_the_text_comes_back_unchanged_from_the_config_route(
        self, client: FlaskClient
    ) -> None:
        client.post("/api/update", json={"prompt": MARKDOWN}, environ_base=LOOPBACK)
        body = config(client)
        assert body["prompt"] == MARKDOWN
        assert body["prompt_html"] == ""


class TestTheApiDescriptionSaysSo:
    @pytest.fixture
    def spec(self, client: FlaskClient) -> dict[str, Any]:
        response = client.get("/apispec_1.json", environ_base=LOOPBACK)
        assert response.status_code == 200
        body = response.get_json()
        assert isinstance(body, dict)
        return body

    @pytest.mark.parametrize(
        ("path", "method"), [("/api/config", "get"), ("/api/update", "post")]
    )
    def test_prompt_html_is_marked_deprecated(
        self, spec: dict[str, Any], path: str, method: str
    ) -> None:
        schema = spec["paths"][path][method]["responses"]["200"]["schema"]
        field = schema["properties"]["prompt_html"]
        assert field.get("deprecated") is True
        assert "空字符串" in field["description"]

    def test_the_config_route_takes_no_html_parameter(
        self, spec: dict[str, Any]
    ) -> None:
        names = [
            p["name"] for p in spec["paths"]["/api/config"]["get"].get("parameters", [])
        ]
        assert "html" not in names


class TestTheServerHasNoMarkdownRenderer:
    @pytest.mark.parametrize(
        "module",
        [
            "ai_intervention_agent.web_ui_markdown",
            "ai_intervention_agent.web_ui_markdown_sandbox",
        ],
    )
    def test_the_renderer_modules_are_gone(self, module: str) -> None:
        assert importlib.util.find_spec(module) is None

    def test_the_web_ui_has_no_render_method(self, ui: WebFeedbackUI) -> None:
        assert not hasattr(ui, "render_markdown")

    def test_the_markdown_libraries_are_not_runtime_dependencies(self) -> None:
        # Markdown is drawn in the browser (``marked``). A server that renders it again needs a
        # new decision, not a quiet new dependency.
        project = tomllib.loads(
            (REPO_ROOT / "pyproject.toml").read_text(encoding="utf-8")
        )["project"]
        names = {
            re.split(r"[<>=!~\[; ]", spec, maxsplit=1)[0].lower().replace("_", "-")
            for spec in project["dependencies"]
        }
        assert names.isdisjoint({"markdown", "pygments"}), names
