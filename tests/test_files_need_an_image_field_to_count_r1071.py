"""R1071: an uploaded file is only read, and only counts as an answer, in an ``image_*`` field.

The upload reader (``extract_uploaded_images``) has always read the files of the fields whose
name starts with ``image_`` and nothing else; the page, the VS Code panel and the auto-resubmit
send ``image_0``, ``image_1`` ...  Two things disagreed with it:

* the OpenAPI text of both submit routes documented a file field called ``images``.  A script
  written from the Swagger page sent ``images=@shot.png``; the server read no file, said ``200``,
  and the agent got the question back answered with nothing ("the user gave no content");
* the rule of R912 ("a request holds an answer when it has ``feedback_text`` or
  ``selected_options``, or a file") counted *any* file.  A request with only ``images=@shot.png``
  therefore passed it, and ``POST /api/tasks/<id>/submit`` completed the task with an empty
  answer; ``POST /api/submit`` did the same in its files branch, which did not ask at all.

The R378 guard (documented parameters are consumed by the handler) did not see it either: it
did not look at parameters written as ``- name: X`` (all of ``task.py``), and it was satisfied by
any string constant in the handler, such as the ``"images"`` key of the answer being built.

Now the docs say ``image_0`` (any name that starts with ``image_``), a request whose only files
are in other fields is ``400 invalid_body`` like any other request without an answer, the task
stays open, and the log names the fields that were ignored.  A file in another field next to
``feedback_text`` or ``selected_options`` still answers (the text is the answer, the file is
ignored, with a WARNING).  The R378 guard reads parameters as YAML and checks ``type: file``
parameters against the upload rule.
"""

from __future__ import annotations

import ast
import io
import itertools
import logging
import re
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
import yaml
from flask.testing import FlaskClient

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.i18n import msg
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_routes._upload_helpers import (
    IMAGE_FIELD_PREFIX,
    is_image_field,
)
from tests.test_feat_post_request_body_field_consumption_r378 import (
    _documented_params,
    _file_field_violations,
)

ROOT = Path(__file__).resolve().parents[1]
ROUTES = ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"
STATIC_JS = ROOT / "src" / "ai_intervention_agent" / "static" / "js"
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
LANGUAGES = ("en", "zh-CN", "zh-TW")
KEY = "feedback.bodyMustBeForm"
CODE = "invalid_body"
MULTIPART = "multipart/form-data"

PNG = b"\x89PNG\r\n\x1a\n" + bytes(64)
FILE_SECRET = b"R1071-FILE-CONTENT-hunter2"

#: Field names a script might use for its picture, none of which the reader looks at.
NOT_IMAGE_FIELDS = (
    "images",
    "image",
    "photo",
    "file",
    "upload",
    "attachment_0",
    "img_0",
    "Image_0",
    "IMAGE_0",
    "my_image_0",
    "images[]",
    "files[]",
)

#: Names that start with the prefix: all of them are image fields.
IMAGE_FIELDS = ("image_0", "image_1", "image_12", "image_", "image_front")

_numbers = itertools.count(1)


def _picture(name: str) -> dict[str, Any]:
    return {name: (io.BytesIO(PNG), "shot.png")}


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r1071", task_id="r1071-ui", auto_resubmit_timeout=0, port=19971
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI) -> FlaskClient:
    return ui.app.test_client()


@pytest.fixture
def task() -> Iterator[str]:
    """A queued question to answer.  The route queue is the process-wide one."""
    shared = get_task_queue()
    task_id = f"r1071-task-{next(_numbers)}"
    assert shared.add_task(task_id=task_id, prompt="p", auto_resubmit_timeout=0)
    try:
        yield task_id
    finally:
        if shared.get_task(task_id) is not None:
            shared.remove_task(task_id)


@pytest.fixture
def events(task: str) -> Iterator[list[tuple[str, str | None, str]]]:
    """The status changes of the question under test, as the MCP call would see them."""
    seen: list[tuple[str, str | None, str]] = []

    def record(task_id: str, old_status: str | None, new_status: str) -> None:
        if task_id == task:
            seen.append((task_id, old_status, new_status))

    shared = get_task_queue()
    shared.register_status_change_callback(record)
    try:
        yield seen
    finally:
        shared.unregister_status_change_callback(record)


def post(client: FlaskClient, task_id: str, **kwargs: Any) -> Any:
    return client.post(
        f"/api/tasks/{task_id}/submit",
        environ_base=LOOPBACK,
        headers={"Accept-Language": "en"},
        content_type=MULTIPART,
        **kwargs,
    )


def legacy_post(client: FlaskClient, **kwargs: Any) -> Any:
    return client.post(
        "/api/submit",
        environ_base=LOOPBACK,
        headers={"Accept-Language": "en"},
        content_type=MULTIPART,
        **kwargs,
    )


def stored(task_id: str) -> Any:
    found = get_task_queue().get_task(task_id)
    assert found is not None
    return found


def completed_tasks() -> list[str]:
    return [
        found.task_id
        for found in get_task_queue().get_all_tasks()
        if found.status == "completed"
    ]


REFUSAL = {
    "success": False,
    "status": "error",
    "error": CODE,
    "message": msg(KEY, lang="en"),
}


def _function(name: str, source: Path) -> ast.FunctionDef:
    tree = ast.parse(source.read_text(encoding="utf-8"))
    for node in ast.walk(tree):
        if isinstance(node, ast.FunctionDef) and node.name == name:
            return node
    raise LookupError(name)


TASK_ROUTE = ("submit_task_feedback", ROUTES / "task.py")
LEGACY_ROUTE = ("submit_feedback", ROUTES / "feedback.py")
ROUTE_POSTS = {
    "task": (TASK_ROUTE, "/api/tasks/{task}/submit"),
    "legacy": (LEGACY_ROUTE, "/api/submit"),
}


class TestAFileInAnotherFieldIsNoAnswer:
    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    def test_the_task_route_refuses_it_like_any_request_without_an_answer(
        self, client: FlaskClient, task: str, name: str
    ) -> None:
        response = post(client, task, data=_picture(name))
        assert response.status_code == 400, response.get_data(as_text=True)[:200]
        assert response.get_json() == REFUSAL

    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    def test_the_question_stays_open_and_nobody_is_told(
        self,
        client: FlaskClient,
        task: str,
        events: list[tuple[str, str | None, str]],
        name: str,
    ) -> None:
        before = stored(task).status
        post(client, task, data=_picture(name))
        after = stored(task)
        assert after.status == before
        assert after.status != "completed"
        assert after.result is None
        assert after.completed_at is None
        assert events == []

    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    def test_the_answer_that_follows_is_taken(
        self, client: FlaskClient, task: str, name: str
    ) -> None:
        assert post(client, task, data=_picture(name)).status_code == 400
        accepted = post(client, task, data=_picture("image_0"))
        assert accepted.status_code == 200, accepted.get_data(as_text=True)[:200]
        answer = stored(task).result
        assert answer is not None
        assert len(answer["images"]) == 1

    def test_several_of_them_are_no_answer_either(
        self, client: FlaskClient, task: str
    ) -> None:
        data = {**_picture("images"), **_picture("photo"), **_picture("file")}
        assert post(client, task, data=data).status_code == 400
        assert stored(task).result is None

    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    def test_the_legacy_route_does_not_close_a_question_with_it(
        self, client: FlaskClient, task: str, name: str
    ) -> None:
        response = legacy_post(client, data=_picture(name))
        assert response.status_code == 400, response.get_data(as_text=True)[:200]
        assert response.get_json() == REFUSAL
        assert completed_tasks() == []
        assert stored(task).result is None

    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    def test_the_legacy_route_does_not_answer_the_task_it_names(
        self, client: FlaskClient, task: str, name: str
    ) -> None:
        response = legacy_post(client, data={"task_id": task, **_picture(name)})
        assert response.status_code == 400, response.get_data(as_text=True)[:200]
        assert stored(task).result is None
        assert stored(task).status != "completed"

    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    def test_the_task_that_is_not_there_is_still_a_404_on_the_task_route(
        self, client: FlaskClient, name: str
    ) -> None:
        response = post(client, "r1071-not-there", data=_picture(name))
        assert response.status_code == 404


class TestAnImageFieldAnswersAsBefore:
    @pytest.mark.parametrize("name", IMAGE_FIELDS)
    def test_a_picture_alone_is_an_answer_on_the_task_route(
        self, client: FlaskClient, task: str, name: str
    ) -> None:
        response = post(client, task, data=_picture(name))
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        answer = stored(task).result
        assert answer is not None
        assert answer["user_input"] == ""
        assert len(answer["images"]) == 1

    @pytest.mark.parametrize("name", IMAGE_FIELDS)
    def test_and_on_the_legacy_route(
        self, client: FlaskClient, task: str, name: str
    ) -> None:
        response = legacy_post(client, data={"task_id": task, **_picture(name)})
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored(task).status == "completed"

    def test_a_file_in_another_field_next_to_it_is_left_out_not_refused(
        self, client: FlaskClient, task: str
    ) -> None:
        data = {**_picture("image_0"), "attachment": (io.BytesIO(PNG), "other.png")}
        response = post(client, task, data=data)
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        answer = stored(task).result
        assert answer is not None
        assert [image["filename"] for image in answer["images"]] == ["shot.png"]

    @pytest.mark.parametrize(
        "order",
        [
            pytest.param(("image_0", "a", "b"), id="the picture first"),
            pytest.param(("a", "image_0", "b"), id="the picture in the middle"),
            pytest.param(("a", "b", "image_0"), id="the picture last"),
        ],
    )
    @pytest.mark.parametrize("which", ROUTE_POSTS)
    def test_the_picture_counts_wherever_it_stands_among_the_files(
        self, client: FlaskClient, task: str, which: str, order: tuple[str, ...]
    ) -> None:
        data: dict[str, Any] = {"task_id": task}
        for name in order:
            data.update(_picture(name))
        _route, url = ROUTE_POSTS[which]
        response = client.post(
            url.format(task=task),
            environ_base=LOOPBACK,
            content_type=MULTIPART,
            data=data,
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        answer = stored(task).result
        assert answer is not None
        assert len(answer["images"]) == 1


class TestAFileNextToAnAnswerIsIgnoredNotRefused:
    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    @pytest.mark.parametrize(
        ("fields", "result"),
        [
            pytest.param(
                {"feedback_text": "hello"},
                {"user_input": "hello", "selected_options": []},
                id="text",
            ),
            pytest.param(
                {"selected_options": '["a"]'},
                {"user_input": "", "selected_options": ["a"]},
                id="options",
            ),
            pytest.param(
                {"feedback_text": "", "selected_options": "[]"},
                {"user_input": "", "selected_options": []},
                id="both empty: what the page sends when nothing was typed or ticked",
            ),
        ],
    )
    def test_the_task_route_takes_the_form_and_leaves_the_file(
        self,
        client: FlaskClient,
        task: str,
        name: str,
        fields: dict[str, str],
        result: dict[str, Any],
    ) -> None:
        response = post(client, task, data={**fields, **_picture(name)})
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored(task).result == result

    @pytest.mark.parametrize("name", NOT_IMAGE_FIELDS)
    def test_the_legacy_route_takes_the_form_and_leaves_the_file(
        self, client: FlaskClient, task: str, name: str
    ) -> None:
        data = {"task_id": task, "feedback_text": "hello", **_picture(name)}
        response = legacy_post(client, data=data)
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        answer = stored(task).result
        assert answer is not None
        assert answer["user_input"] == "hello"
        assert answer["images"] == []


Line = tuple[int, str]


class TestTheLog:
    @pytest.fixture
    def lines(self, monkeypatch: pytest.MonkeyPatch) -> list[Line]:
        """Every log call, as ``(level, text)``, before the logger's level filter."""
        seen: list[Line] = []

        def record(
            self: EnhancedLogger, level: int, message: str, *args: Any, **_kwargs: Any
        ) -> None:
            seen.append((level, EnhancedLogger._render(message, args)))

        monkeypatch.setattr(EnhancedLogger, "log", record)
        return seen

    @staticmethod
    def _warnings(lines: list[Line], marker: str) -> list[str]:
        return [
            text for level, text in lines if level == logging.WARNING and marker in text
        ]

    def test_the_refusal_names_the_field_the_file_was_in(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        post(client, task, data=_picture("photo"))
        (refusal,) = self._warnings(lines, "没有答案")
        assert "file_fields=['photo']" in refusal

    def test_the_legacy_refusal_names_it_too(
        self, client: FlaskClient, lines: list[Line]
    ) -> None:
        legacy_post(client, data=_picture("images"))
        (refusal,) = self._warnings(lines, "没有答案")
        assert "file_fields=['images']" in refusal

    def test_a_request_without_files_logs_an_empty_list(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        post(client, task, data={"user_input": "x"})
        (refusal,) = self._warnings(lines, "没有答案")
        assert "file_fields=[]" in refusal

    def test_an_ignored_file_next_to_an_answer_is_warned_about_once(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        data = {"feedback_text": "hello", **_picture("photo"), **_picture("images")}
        assert post(client, task, data=data).status_code == 200
        (warning,) = self._warnings(lines, "已忽略")
        assert IMAGE_FIELD_PREFIX in warning
        assert "已忽略 2 个" in warning
        assert "'photo'" in warning
        assert "'images'" in warning

    def test_the_legacy_route_warns_about_it_as_well(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        data = {"task_id": task, "feedback_text": "hello", **_picture("photo")}
        assert legacy_post(client, data=data).status_code == 200
        (warning,) = self._warnings(lines, "已忽略")
        assert "'photo'" in warning

    def test_image_fields_alone_cause_no_such_warning(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        post(client, task, data={**_picture("image_0"), **_picture("image_1")})
        assert self._warnings(lines, "已忽略") == []

    def test_only_five_names_are_listed_and_each_is_cut(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        data: dict[str, Any] = {"feedback_text": "x"}
        for index in range(8):
            data.update(_picture(f"{index}-" + "n" * 100))
        assert post(client, task, data=data).status_code == 200
        (warning,) = self._warnings(lines, "已忽略")
        assert "已忽略 8 个" in warning
        assert warning.count("-" + "n" * 38) == 5
        assert "n" * 60 not in warning

    def test_the_refusal_lists_at_most_five_names_each_cut(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        data = {}
        for index in range(8):
            data.update(_picture(f"{index}-" + "n" * 100))
        assert post(client, task, data=data).status_code == 400
        (refusal,) = self._warnings(lines, "没有答案")
        assert refusal.count("-" + "n" * 38) == 5
        assert "n" * 60 not in refusal

    def test_no_content_and_no_filename_of_the_file_gets_into_the_log(
        self, client: FlaskClient, task: str, lines: list[Line]
    ) -> None:
        secret_name = "R1071-SECRET-FILENAME.png"
        refused = post(
            client,
            task,
            data={"photo": (io.BytesIO(FILE_SECRET), secret_name)},
        )
        assert refused.status_code == 400
        answered = post(
            client,
            task,
            data={
                "feedback_text": "hello",
                "photo": (io.BytesIO(FILE_SECRET), secret_name),
            },
        )
        assert answered.status_code == 200
        assert self._warnings(lines, "没有答案") and self._warnings(lines, "已忽略")
        for level, text in lines:
            for marker in ("hunter2", "R1071-FILE-CONTENT", secret_name):
                assert marker not in text, f"{logging.getLevelName(level)}: {text}"


class TestTheMessage:
    @pytest.mark.parametrize("language", LANGUAGES)
    def test_it_names_the_field_a_picture_goes_in(self, language: str) -> None:
        text = msg(KEY, lang=language)
        assert "image_0" in text
        assert "image_1" in text

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_it_still_says_what_an_answer_is_made_of(self, language: str) -> None:
        text = msg(KEY, lang=language)
        for needle in ("feedback_text", "selected_options", "multipart/form-data"):
            assert needle in text, (language, needle)

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_route_says_it_in_the_language_that_was_asked_for(
        self, client: FlaskClient, task: str, language: str
    ) -> None:
        response = client.post(
            f"/api/tasks/{task}/submit",
            environ_base=LOOPBACK,
            headers={"Accept-Language": language},
            content_type=MULTIPART,
            data=_picture("photo"),
        )
        assert response.status_code == 400
        assert response.get_json()["message"] == msg(KEY, lang=language)
        assert "image_0" in response.get_json()["message"]


def _doc_spec(route: tuple[str, Path]) -> dict[str, Any]:
    doc = ast.get_docstring(_function(*route), clean=True)
    assert doc is not None
    return yaml.safe_load(doc.split("---", 1)[1])


def _documented_file_fields(route: tuple[str, Path]) -> list[dict[str, Any]]:
    return [
        param
        for param in _doc_spec(route)["parameters"]
        if param.get("in") == "formData" and param.get("type") == "file"
    ]


class TestTheDocsAreTrue:
    @pytest.mark.parametrize("which", ROUTE_POSTS)
    def test_the_documented_file_field_is_one_the_reader_reads(
        self, which: str
    ) -> None:
        fields = _documented_file_fields(ROUTE_POSTS[which][0])
        assert [field["name"] for field in fields] == ["image_0"]
        assert all(is_image_field(field["name"]) for field in fields)

    @pytest.mark.parametrize("which", ROUTE_POSTS)
    def test_no_documented_parameter_is_called_images(self, which: str) -> None:
        names = [p["name"] for p in _doc_spec(ROUTE_POSTS[which][0])["parameters"]]
        assert "images" not in names

    @pytest.mark.parametrize("which", ROUTE_POSTS)
    def test_the_text_says_what_the_prefix_is_and_what_happens_to_other_names(
        self, which: str
    ) -> None:
        (field,) = _documented_file_fields(ROUTE_POSTS[which][0])
        text = field["description"]
        for needle in (IMAGE_FIELD_PREFIX, "image_1", "10 MB", "100 MB", "400"):
            assert needle in text, needle

    @pytest.mark.parametrize("which", ROUTE_POSTS)
    def test_the_400_description_names_the_image_field_rule(self, which: str) -> None:
        text = _doc_spec(ROUTE_POSTS[which][0])["responses"][400]["description"]
        assert IMAGE_FIELD_PREFIX in text

    @pytest.mark.parametrize("which", ROUTE_POSTS)
    def test_a_picture_sent_under_the_documented_name_is_read(
        self, client: FlaskClient, task: str, which: str
    ) -> None:
        # what the page says works, works: take the name from the OpenAPI text itself
        route, url = ROUTE_POSTS[which]
        (field,) = _documented_file_fields(route)
        response = client.post(
            url.format(task=task),
            environ_base=LOOPBACK,
            content_type=MULTIPART,
            data={"task_id": task, **_picture(field["name"])},
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        answer = stored(task).result
        assert answer is not None
        assert len(answer["images"]) == 1

    @pytest.mark.parametrize("which", ROUTE_POSTS)
    def test_a_picture_sent_under_the_old_documented_name_is_refused(
        self, client: FlaskClient, task: str, which: str
    ) -> None:
        # ``images`` is what the page used to say; nothing read it
        _route, url = ROUTE_POSTS[which]
        response = client.post(
            url.format(task=task),
            environ_base=LOOPBACK,
            content_type=MULTIPART,
            data={"task_id": task, **_picture("images")},
        )
        assert response.status_code == 400
        assert stored(task).result is None


def _handler(source: str) -> ast.FunctionDef:
    node = ast.parse(source).body[0]
    assert isinstance(node, ast.FunctionDef)
    return node


READS_THE_FILES = """
def handler():
    images = extract_uploaded_images(request)
    return {"images": images}
"""
READS_THE_FILES_THROUGH_A_MODULE = """
def handler():
    images = _upload_helpers.extract_uploaded_images(request)
    return {"images": images}
"""
DOES_NOT_READ_THEM = """
def handler():
    logger.info("a call")
    text = extract_text(request)
    later = extract_uploaded_images_later(request)
    result = {}
    result["images"] = []
    return jsonify(result)
"""


def _params(*files: tuple[str, str]) -> list[tuple[str, str, str]]:
    return [(name, "formData", kind) for name, kind in files]


class TestTheGuardSeesIt:
    def test_a_file_field_the_reader_does_not_read_is_a_violation(self) -> None:
        found = _file_field_violations(
            "x", _handler(READS_THE_FILES), _params(("images", "file"))
        )
        assert len(found) == 1
        assert "'images'" in found[0]
        assert "image_" in found[0]

    def test_the_old_docs_would_have_failed_the_guard(self) -> None:
        # the real handlers, the old parameter name: the string ``"images"`` is in both bodies
        # (it is the key of the answer), which is what satisfied the old guard
        for route in (TASK_ROUTE, LEGACY_ROUTE):
            handler = _function(*route)
            strings = {
                node.value
                for node in ast.walk(handler)
                if isinstance(node, ast.Constant) and isinstance(node.value, str)
            }
            assert "images" in strings
            assert _file_field_violations(
                route[0], handler, _params(("images", "file"))
            )
            assert (
                _file_field_violations(route[0], handler, _params(("image_0", "file")))
                == []
            )

    def test_a_good_name_with_a_handler_that_never_reads_files_is_a_violation(
        self,
    ) -> None:
        found = _file_field_violations(
            "x", _handler(DOES_NOT_READ_THEM), _params(("image_0", "file"))
        )
        assert len(found) == 1
        assert "extract_uploaded_images" in found[0]

    def test_a_good_name_with_a_handler_that_reads_them_is_fine(self) -> None:
        assert (
            _file_field_violations(
                "x", _handler(READS_THE_FILES), _params(("image_0", "file"))
            )
            == []
        )

    def test_the_reader_may_be_called_through_its_module(self) -> None:
        assert (
            _file_field_violations(
                "x",
                _handler(READS_THE_FILES_THROUGH_A_MODULE),
                _params(("image_0", "file")),
            )
            == []
        )

    def test_only_formdata_files_are_judged_by_this_rule(self) -> None:
        handler = _handler(DOES_NOT_READ_THEM)
        assert _file_field_violations("x", handler, _params(("images", "string"))) == []
        assert _file_field_violations("x", handler, [("images", "query", "file")]) == []
        assert _file_field_violations("x", handler, []) == []

    @pytest.mark.parametrize(
        "route", [TASK_ROUTE, LEGACY_ROUTE], ids=["task", "legacy"]
    )
    def test_the_real_routes_pass(self, route: tuple[str, Path]) -> None:
        doc = ast.get_docstring(_function(*route))
        assert doc is not None
        assert (
            _file_field_violations(route[0], _function(*route), _documented_params(doc))
            == []
        )

    def test_parameters_written_as_dash_name_are_read_now(self) -> None:
        # ``task.py`` writes ``- name: X``; the old reader looked for lines that start with ``name:``
        doc = ast.get_docstring(_function(*TASK_ROUTE))
        assert doc is not None
        found = {name: (where, kind) for name, where, kind in _documented_params(doc)}
        assert found["task_id"] == ("path", "string")
        assert found["feedback_text"] == ("formData", "string")
        assert found["selected_options"] == ("formData", "string")
        assert found["image_0"] == ("formData", "file")

    def test_parameters_written_as_dash_in_are_read_too(self) -> None:
        doc = ast.get_docstring(_function(*LEGACY_ROUTE))
        assert doc is not None
        found = {name: (where, kind) for name, where, kind in _documented_params(doc)}
        assert found["image_0"] == ("formData", "file")
        assert found["task_id"] == ("formData", "string")

    def test_body_schema_fields_are_still_read(self) -> None:
        doc = ast.get_docstring(_function("create_task", ROUTES / "task.py"))
        assert doc is not None
        names = {name for name, where, _ in _documented_params(doc) if where == "body"}
        assert {"prompt", "predefined_options", "prompt_images"} <= names


class TestOneDefinitionOfWhatAnImageFieldIs:
    def test_the_prefix_is_what_the_clients_send(self) -> None:
        assert IMAGE_FIELD_PREFIX == "image_"
        assert is_image_field("image_0")
        assert is_image_field("image_")
        assert not is_image_field("images")
        assert not is_image_field("Image_0")
        assert not is_image_field("my_image_0")
        assert not is_image_field("")

    @pytest.mark.parametrize(
        ("name", "source"),
        [
            ("extract_uploaded_images", ROUTES / "_upload_helpers.py"),
            ("request_holds_an_answer", ROUTES / "_task_answer.py"),
        ],
    )
    def test_the_reader_and_the_rule_ask_the_same_function(
        self, name: str, source: Path
    ) -> None:
        calls = {
            node.func.id
            for node in ast.walk(_function(name, source))
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
        }
        assert "is_image_field" in calls

    def test_no_route_module_spells_the_prefix_out_again(self) -> None:
        spelled: list[str] = []
        for source in sorted(ROUTES.glob("*.py")):
            tree = ast.parse(source.read_text(encoding="utf-8"))
            for node in ast.walk(tree):
                if isinstance(node, ast.Constant) and node.value == IMAGE_FIELD_PREFIX:
                    spelled.append(f"{source.name}:{node.lineno}")
        assert len(spelled) == 1, spelled
        assert spelled[0].startswith("_upload_helpers.py:")

    def test_the_legacy_files_branch_asks_the_rule(self) -> None:
        # the branch used to be entered on ``request.files`` alone and never asked
        branch = next(
            node
            for node in ast.walk(_function(*LEGACY_ROUTE))
            if isinstance(node, ast.If)
            and isinstance(node.test, ast.Attribute)
            and node.test.attr == "files"
        )
        asked = [
            node
            for stmt in branch.body
            for node in ast.walk(stmt)
            if isinstance(node, ast.Call)
            and isinstance(node.func, ast.Name)
            and node.func.id == "request_holds_an_answer"
        ]
        assert len(asked) == 1
        # ... before it reads anything from the form
        first_read = min(
            node.lineno
            for stmt in branch.body
            for node in ast.walk(stmt)
            if isinstance(node, ast.Attribute) and node.attr == "form"
        )
        assert asked[0].lineno < first_read

    @pytest.mark.parametrize(
        "source",
        [
            STATIC_JS / "app.js",
            STATIC_JS / "multi_task.js",
            ROOT / "packages" / "vscode" / "webview-ui.js",
        ],
        ids=lambda path: path.name,
    )
    def test_every_client_sends_pictures_in_image_fields(self, source: Path) -> None:
        text = source.read_text(encoding="utf-8")
        appended = re.findall(r"append\(\s*[`'\"]image_", text)
        assert appended, source.name
        # and none of them puts a picture in some other field
        assert not re.search(
            r"append\(\s*[`'\"](?:images|image|photo|file)[`'\"]", text
        ), source.name
