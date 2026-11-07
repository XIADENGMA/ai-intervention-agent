"""R1009: an answered task does not take one of the places of the queue.

The queue takes ``max_tasks`` (10) tasks.  An answered task stays in it until the cleanup removes it
(10 s after the answer; the cleanup thread looks every 5 s, and ``GET /api/tasks`` cleans up at most
every 30 s), so that the MCP side can still fetch the answer, while the page and the VS Code panel no
longer show it.  ``add_task`` counted every task it held, so for 10 to 15 s after each answer the
answered task took a place: with several agents asking at once, a new question was refused with
"任务队列已满或任务ID重复", the AI got an error, and the user saw fewer than ten questions.

Only unanswered tasks count now.  An answer frees its place at once; the answered task is still there
for the MCP side to fetch, and its ID stays taken until the cleanup removes it; ``max`` in the counts
is the number of unanswered tasks the queue takes, and ``total`` can be above it while answered tasks
wait.  A queue of ten unanswered tasks still refuses the eleventh.
"""

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent.task_queue import TaskQueue
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
CAPACITY = 3


def fill(queue: TaskQueue, *names: str) -> None:
    for name in names:
        assert queue.add_task(name, f"question {name}", auto_resubmit_timeout=600), name


class TestTheQueue:
    def test_a_queue_of_unanswered_tasks_refuses_one_more(self) -> None:
        queue = TaskQueue(max_tasks=CAPACITY)
        fill(queue, "a", "b", "c")

        assert queue.add_task("d", "question d") is False
        assert queue.get_task("d") is None

    def test_an_answer_frees_its_place_at_once(self) -> None:
        queue = TaskQueue(max_tasks=CAPACITY)
        fill(queue, "a", "b", "c")

        assert queue.complete_task("a", {"user_input": "yes"})

        assert queue.add_task("d", "question d") is True
        assert queue.add_task("e", "question e") is False, "three unanswered again"

    def test_the_answered_task_is_still_there_to_fetch(self) -> None:
        queue = TaskQueue(max_tasks=CAPACITY)
        fill(queue, "a", "b", "c")
        queue.complete_task("a", {"user_input": "yes"})
        fill(queue, "d")

        answered = queue.get_task("a")
        assert answered is not None
        assert answered.status == "completed"
        assert answered.result == {"user_input": "yes"}

    def test_an_answered_id_stays_taken_until_the_cleanup(self) -> None:
        queue = TaskQueue(max_tasks=CAPACITY)
        fill(queue, "a")
        queue.complete_task("a", {"user_input": "yes"})

        assert queue.add_task("a", "again") is False
        assert queue.cleanup_completed_tasks(age_seconds=-1) == 1
        assert queue.add_task("a", "again") is True

    def test_the_counts_can_hold_more_than_max_while_answers_wait(self) -> None:
        queue = TaskQueue(max_tasks=CAPACITY)
        fill(queue, "a", "b", "c")
        queue.complete_task("a", {"user_input": "yes"})
        fill(queue, "d")

        counts = queue.get_task_count()

        assert counts["max"] == CAPACITY
        assert counts["total"] == CAPACITY + 1
        assert counts["completed"] == 1
        assert counts["pending"] + counts["active"] == CAPACITY

    def test_a_restart_brings_back_the_unanswered_tasks_only(
        self, tmp_path: Path
    ) -> None:
        path = tmp_path / "tasks.json"
        queue = TaskQueue(max_tasks=CAPACITY, persist_path=str(path))
        fill(queue, "a", "b", "c")
        queue.complete_task("a", {"user_input": "yes"})
        fill(queue, "d")

        again = TaskQueue(max_tasks=CAPACITY, persist_path=str(path))

        assert sorted(t.task_id for t in again.get_all_tasks()) == ["b", "c", "d"]
        assert again.add_task("e", "question e") is False


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r1009", task_id="r1009-initial", auto_resubmit_timeout=0, port=19109
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch) -> Iterator[FlaskClient]:
    queue = get_task_queue()
    queue.clear_all_tasks()
    monkeypatch.setattr(queue, "max_tasks", CAPACITY)
    try:
        yield ui.app.test_client()
    finally:
        queue.clear_all_tasks()


def create(client: FlaskClient, task_id: str) -> int:
    response = client.post(
        "/api/tasks",
        json={"task_id": task_id, "prompt": "p", "auto_resubmit_timeout": 600},
        environ_base=LOOPBACK,
    )
    return response.status_code


class TestThroughTheRoutes:
    def test_a_question_after_an_answer_is_taken(self, client: FlaskClient) -> None:
        assert [create(client, name) for name in ("a", "b", "c", "d")] == [
            200,
            200,
            200,
            409,
        ]

        answer = client.post(
            "/api/tasks/a/submit",
            data={"feedback_text": "yes", "selected_options": "[]"},
            environ_base=LOOPBACK,
        )
        assert answer.status_code == 200

        assert create(client, "d") == 200
        assert create(client, "e") == 409

    def test_the_mcp_side_can_still_read_the_answer(self, client: FlaskClient) -> None:
        for name in ("a", "b", "c"):
            assert create(client, name) == 200
        client.post(
            "/api/tasks/a/submit",
            data={"feedback_text": "yes", "selected_options": "[]"},
            environ_base=LOOPBACK,
        )
        assert create(client, "d") == 200

        details = client.get("/api/tasks/a", environ_base=LOOPBACK)

        assert details.status_code == 200
        task = details.get_json()["task"]
        assert task["status"] == "completed"
