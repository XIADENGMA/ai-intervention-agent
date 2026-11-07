"""R1006: ``POST /api/tasks`` takes only task IDs that the page and the VS Code panel can address.

The MCP server generates every task ID it uses (``server_config._generate_task_id``: a cleaned
project name, ``-`` and a UUID), and that generator says why the ID must stay plain: it goes into URL
paths, query strings, CSS attribute selectors, HTML attributes and logs.  The route that creates the
task took any non-blank string, though, and any client that can reach the API can call it.  The page
and the panel address a task as ``/api/tasks/<encodeURIComponent(id)>/<action>``, so:

* an ID with ``/`` was created and then answered ``404`` to its details, its answer and its closing,
  because Werkzeug decodes ``%2F`` before it matches the route: a question nobody could answer or
  remove, kept across restarts and counted against the ten places of the queue;
* ``.`` and ``..`` are not encoded, and a browser resolves them as path segments, so the answer to a
  task called ``..`` went to ``/api/submit``, which gives an answer without a ``task_id`` to the active
  task: the user's answer reached another question;
* a 100 000-character ID was created, and no client could send the URL that names it.

The route now refuses ``.``, ``..``, an ID with ``/`` or a control character, and one longer than 512
characters (a generated ID is at most a 255-character directory name, ``-`` and 36 characters), with
``400`` and a sentence that says which.  Every other ID is taken as before, and every ID it takes is
one the page can address.
"""

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path
from urllib.parse import quote, urljoin, urlsplit

import pytest
from flask.testing import FlaskClient
from werkzeug.exceptions import HTTPException

from ai_intervention_agent import server_config
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_routes import task as task_routes

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}

#: What ``encodeURIComponent`` leaves alone besides letters and digits.
JS_URI_COMPONENT_SAFE = "-_.!~*'()"

REFUSED = {
    "dot": ".",
    "dot dot": "..",
    "dot dot with spaces": "  ..  ",
    "slash": "a/b",
    "path": "../../etc/passwd",
    "only a slash": "/",
    "nul": "a\x00b",
    "newline": "a\nINFO forged",
    "tab": "a\tb",
    "del": "a\x7fb",
    "c1 control": "a\x85b",
    "too long": "x" * 513,
}

ACCEPTED = {
    "question mark": "a?b",
    "hash": "a#b",
    "colon": "session:42",
    "space": "my task",
    "chinese": "任务-1",
    "backslash": "a\\b",
    "encoded dot dot": "%2e%2e",
    "encoded slash": "a%2Fb",
    "three dots": "...",
    "leading dot": ".hidden",
    "trailing dot": "end.",
    "accent": "café",
    "longest": "x" * 512,
}


def page_path(task_id: str, action: str = "") -> str:
    """The path the page and the panel request for a task, after the browser resolved it."""
    path = f"/api/tasks/{quote(task_id, safe=JS_URI_COMPONENT_SAFE)}"
    if action:
        path += f"/{action}"
    return urlsplit(urljoin("http://127.0.0.1/", path)).path


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r1006", task_id="r1006-initial", auto_resubmit_timeout=0, port=19106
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


def create(client: FlaskClient, task_id: str):
    return client.post(
        "/api/tasks",
        json={"task_id": task_id, "prompt": "p", "auto_resubmit_timeout": 600},
        environ_base=LOOPBACK,
    )


class TestRefused:
    @pytest.mark.parametrize("task_id", list(REFUSED.values()), ids=list(REFUSED))
    def test_with_400_and_nothing_created(
        self, client: FlaskClient, task_id: str
    ) -> None:
        queue = get_task_queue()
        before = len(queue.get_all_tasks())

        response = create(client, task_id)

        assert response.status_code == 400
        body = response.get_json()
        assert body["success"] is False
        assert "task_id" in body["error"]
        assert len(queue.get_all_tasks()) == before
        assert queue.get_task(task_id) is None
        assert queue.get_task(task_id.strip()) is None

    @pytest.mark.parametrize(
        ("task_id", "said"),
        [("..", ". 或 .."), ("a/b", "/"), ("a\x00b", "控制字符"), ("x" * 513, "512")],
    )
    def test_the_answer_says_which_rule(
        self, client: FlaskClient, task_id: str, said: str
    ) -> None:
        assert said in create(client, task_id).get_json()["error"]


class TestAcceptedIdsAreAddressable:
    @pytest.mark.parametrize("task_id", list(ACCEPTED.values()), ids=list(ACCEPTED))
    def test_details_and_the_answer_reach_that_task(
        self, client: FlaskClient, task_id: str
    ) -> None:
        assert create(client, "r1006-other").status_code == 200
        assert create(client, task_id).status_code == 200
        queue = get_task_queue()
        active = queue.get_active_task()
        assert active is not None and active.task_id == "r1006-other"

        details = client.get(page_path(task_id), environ_base=LOOPBACK)
        assert details.status_code == 200
        assert details.get_json()["task"]["task_id"] == task_id

        answer = client.post(
            page_path(task_id, "submit"),
            data={"feedback_text": "for this one", "selected_options": "[]"},
            environ_base=LOOPBACK,
        )
        assert answer.status_code == 200
        answered, other = queue.get_task(task_id), queue.get_task("r1006-other")
        assert answered is not None and answered.status == "completed"
        assert other is not None and other.status != "completed", (
            "the answer must not reach another task"
        )

    def test_a_generated_id_is_addressable(self, client: FlaskClient) -> None:
        task_id = server_config._generate_task_id()

        assert create(client, task_id).status_code == 200
        assert client.get(page_path(task_id), environ_base=LOOPBACK).status_code == 200


class TestWhyTheRuleIsThere:
    def test_the_page_path_of_dot_dot_is_the_route_that_answers_the_active_task(
        self,
    ) -> None:
        assert page_path("..", "submit") == "/api/submit"
        assert page_path(".", "submit") == "/api/tasks/submit"
        assert page_path("..%2F", "submit").startswith("/api/tasks/")

    def test_a_slash_does_not_survive_the_route_matching(
        self, ui: WebFeedbackUI
    ) -> None:
        adapter = ui.app.url_map.bind("127.0.0.1")
        with pytest.raises(HTTPException):
            adapter.match("/api/tasks/a/b/submit", method="POST")


class TestGeneratedIdsAlwaysPass:
    @pytest.mark.parametrize(
        "directory",
        [
            "my project #1",
            "..",
            ".",
            "日本語のプロジェクト",
            "x" * 255,
            "",
            "emoji 😀 dir",
            "a\\b",
        ],
    )
    def test_whatever_the_project_directory(
        self, directory: str, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            server_config,
            "safe_cwd",
            lambda: Path("/tmp") / directory if directory else None,
        )

        task_id = server_config._generate_task_id()

        assert task_routes._task_id_unusable_reason(task_id) is None, task_id
        assert len(task_id) <= task_routes.TASK_ID_MAX_LENGTH


def test_the_api_description_states_the_rule() -> None:
    source = Path(task_routes.__file__).read_text(encoding="utf-8")

    assert f"maxLength: {task_routes.TASK_ID_MAX_LENGTH}" in source
    assert '不能是 "." 或 ".."，不能含 "/" 和控制字符' in source
