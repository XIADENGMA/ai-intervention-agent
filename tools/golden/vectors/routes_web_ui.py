"""Record the requests of `tests/test_web_ui_routes.py` against the real Flask app and a real queue.

The Python tests patch `get_task_queue`, the upload validator and the clock, and then read what
the route passed to the mock. Here no part is patched. Each script copies the request of one test,
with its values, and the record after each request holds the answer, the tasks that changed, the
active task and the single-task page. That is what the mock calls stood for: the stored answer is
the `complete_task` call, the new task is the `add_task` call, the active id is the
`set_active_task` call.

A mocked validator says "valid" or "invalid" for a file. The real one reads the bytes, so a case
that the test makes valid gets two files here, the bytes of the test and a real picture.

Each request carries the status that its test asserts (and the body key when the test reads one).
The recorder fails when Python disagrees, so a script cannot drift from its test.

The cases that cannot be played this way are not here: a queue that raises, a lock that raises,
a validator that raises, and the clock readings. `tests/routes_web_ui_failures.rs` and
`tests/routes_web_ui_clock.rs` hold those.

`crates/ai-intervention-agent/tests/routes_web_ui_tasks.rs` plays the same scripts on the Rust
router.
"""

from __future__ import annotations

import json
import mimetypes
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_write_play as play_module
import _uploads_images as pics
from _tasks_write_steps import (
    JSON_TYPE,
    file,
    form_request,
    json_request,
    multipart_request,
    repeat,
    request,
)
from _util import write_vectors

from ai_intervention_agent.server_config import MAX_MESSAGE_LENGTH

PNG = pics.png(16, 8)
JPEG = pics.jpeg(0xE0, seed=1)
#: A PNG signature and nothing a decoder can read.
PNG_HEAD = b"\x89PNG\r\n\x1a\nfakedata"
JPEG_HEAD = b"\xff\xd8\xff\xe0fake"

Check = Callable[[Any], bool]


def add(task_id: str, prompt: str = "", **fields: Any) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, **fields}


def activate(task_id: str) -> dict[str, Any]:
    return {"op": "activate", "task_id": task_id}


def complete(task_id: str, result: dict[str, Any]) -> dict[str, Any]:
    return {"op": "complete", "task_id": task_id, "result": result}


def advance(seconds: float) -> dict[str, Any]:
    return {"op": "advance", "seconds": seconds}


def answer(text: str = "ok") -> dict[str, Any]:
    return {"user_input": text, "selected_options": [], "images": []}


def get(request_id: str, path: str) -> dict[str, Any]:
    return request(request_id, path, method="GET")


def post(request_id: str, path: str) -> dict[str, Any]:
    """A POST with no body and no content type."""
    return request(request_id, path)


def raw_json(request_id: str, path: str, text: str) -> dict[str, Any]:
    """Text that claims to be JSON."""
    return request(request_id, path, body=text, content_type=JSON_TYPE)


def part_type(filename: str) -> str:
    """The type that the Flask test client gives a file part of this name."""
    return mimetypes.guess_type(filename)[0] or "application/octet-stream"


def upload(name: str, data: bytes, filename: str) -> dict[str, Any]:
    return file(name, data, filename=filename, content_type=part_type(filename))


class Script:
    """A scenario, and what each test says about the answer to each of its requests."""

    def __init__(self, name: str, **fields: Any) -> None:
        self.name = name
        self.fields = fields
        self.steps: list[dict[str, Any]] = []
        self.expected: dict[str, tuple[int, Check | None]] = {}

    def queue(self, *steps: dict[str, Any]) -> Script:
        self.steps.extend(steps)
        return self

    def send(
        self, step: dict[str, Any], status: int, check: Check | None = None
    ) -> Script:
        self.steps.append(step)
        self.expected[step["id"]] = (status, check)
        return self

    def scenario(self) -> dict[str, Any]:
        return play_module.scenario(self.name, self.steps, **self.fields)

    def verify(self, answers: list[dict[str, Any]]) -> None:
        sent = [step for step in self.steps if step["op"] == "request"]
        assert len(sent) == len(answers), self.name
        for step, got in zip(sent, answers, strict=True):
            status, check = self.expected[step["id"]]
            where = f"{self.name}: {step['id']}"
            assert got["status"] == status, f"{where}: {got['status']} {got['body']}"
            if check is not None:
                body = json.loads(got["body"])
                assert check(body), f"{where}: {got['body']}"


def one(
    name: str,
    queue: list[dict[str, Any]],
    step: dict[str, Any],
    status: int,
    check: Check | None = None,
    **fields: Any,
) -> Script:
    return Script(name, **fields).queue(*queue).send(step, status, check)


# ----------------------------------------------------------------------------- POST /api/submit


def submit_scripts() -> list[Script]:
    scripts = [
        one(
            "submit_json_body_success",
            [add("active-1", "p"), activate("active-1")],
            json_request(
                "send",
                "/api/submit",
                {"feedback_text": "looks good", "selected_options": ["A"]},
            ),
            200,
            lambda body: body["status"] == "success",
        ),
        one(
            "submit_json_task_id_not_found",
            [],
            json_request(
                "send",
                "/api/submit",
                {"task_id": "nonexistent", "feedback_text": "hello"},
            ),
            404,
        ),
        one(
            "submit_json_task_id_exists",
            [add("existing-task", "p")],
            json_request(
                "send",
                "/api/submit",
                {"task_id": "existing-task", "feedback_text": "done"},
            ),
            200,
        ),
        one(
            "submit_json_no_active_task",
            [],
            json_request("send", "/api/submit", {"feedback_text": "standalone"}),
            200,
        ),
        one(
            "submit_json_parse_fail_is_400_and_completes_nothing",
            [add("active-1", "p"), activate("active-1")],
            raw_json("send", "/api/submit", "not valid json at all"),
            400,
            lambda body: body["error"] == "invalid_json",
        ),
        one(
            "submit_form_invalid_json_options",
            [add("a1", "p"), activate("a1")],
            form_request(
                "send",
                "/api/submit",
                [("feedback_text", "hello"), ("selected_options", "not-valid-json")],
            ),
            200,
        ),
        one(
            "submit_form_normal",
            [add("a2", "p"), activate("a2")],
            form_request(
                "send",
                "/api/submit",
                [("feedback_text", "form feedback"), ("selected_options", '["opt1"]')],
            ),
            200,
        ),
    ]
    # The test mocks the validator to "valid", "invalid" or "raises". A case that the test makes
    # valid gets the bytes of the test and a picture that the real validator accepts. The test
    # that makes the validator raise gets the closest input that the real one refuses.
    for name, data, filename, task, options in [
        ("test_bytes_png", PNG_HEAD, "test.png", "multi-1", "[]"),
        ("real_png", PNG, "test.png", "multi-1", "[]"),
        ("test_bytes_jpeg", JPEG_HEAD, "large.jpg", "multi-3", "[]"),
        ("real_jpeg", JPEG, "large.jpg", "multi-3", "[]"),
        ("refused_file", b"malicious", "bad.exe", "multi-2", "[]"),
        ("refused_png_name", b"data", "crash.png", "multi-4", "[]"),
        ("invalid_json_options", b"data", "img.png", "multi-5", "{bad json}"),
    ]:
        scripts.append(
            one(
                f"submit_multipart_{name}",
                [add(task, "p"), activate(task)],
                multipart_request(
                    "send",
                    "/api/submit",
                    fields=[("feedback_text", name), ("selected_options", options)],
                    files=[upload("image_0", data, filename)],
                ),
                200,
            )
        )
    scripts += [
        one(
            "submit_multipart_non_image_file_key_ignored",
            [add("multi-6", "p"), activate("multi-6")],
            multipart_request(
                "send",
                "/api/submit",
                fields=[("feedback_text", "no img"), ("selected_options", "[]")],
                files=[upload("document_0", b"data", "doc.pdf")],
            ),
            200,
        ),
        one(
            "submit_multipart_file_without_filename",
            [add("multi-edge", "p"), activate("multi-edge")],
            multipart_request(
                "send",
                "/api/submit",
                fields=[("feedback_text", "edge"), ("selected_options", "[]")],
                files=[upload("image_0", b"data", "")],
            ),
            200,
        ),
    ]
    return scripts


# ----------------------------------------------------------------------------- POST /api/update


def update_script() -> Script:
    s = Script("update_content", page={"prompt": "route test", "task_id": "rt-base"})

    def update(request_id: str, body: Any, status: int, check: Check | None = None):
        s.send(json_request(request_id, "/api/update", body), status, check)

    s.send(
        raw_json("invalid_json", "/api/update", "not json"), 400, _error("invalid_json")
    )
    s.send(
        raw_json("non_dict_body", "/api/update", json.dumps([1, 2])),
        400,
        _error("invalid_body"),
    )
    update("missing_prompt", {"not_prompt": "x"}, 400, _error("missing_field"))
    update("non_string_prompt", {"prompt": 123}, 400, _error("invalid_field_type"))
    s.send(
        request(
            "prompt_too_long",
            "/api/update",
            body=['{"prompt":"', repeat("x", MAX_MESSAGE_LENGTH + 1), '"}'],
            content_type=JSON_TYPE,
        ),
        200,
    )
    update(
        "options_none",
        {"prompt": "hello", "predefined_options": None},
        200,
        lambda body: body["predefined_options"] == [],
    )
    update("options_non_list", {"prompt": "hello", "predefined_options": "string"}, 400)
    update(
        "options_non_string_items",
        {"prompt": "hello", "predefined_options": [123, "valid", "", "  "]},
        200,
        lambda body: body["predefined_options"] == ["valid"],
    )
    update(
        "option_too_long",
        {"prompt": "hello", "predefined_options": ["o" * 501]},
        200,
        lambda body: body["predefined_options"][0].endswith("..."),
    )
    update(
        "task_id_none",
        {"prompt": "hello", "task_id": None},
        200,
        lambda body: body["task_id"] is None,
    )
    update(
        "task_id_string",
        {"prompt": "hello", "task_id": "  t-1  "},
        200,
        lambda body: body["task_id"] == "t-1",
    )
    update(
        "task_id_non_string",
        {"prompt": "hello", "task_id": 42},
        200,
        lambda body: body["task_id"] == "42",
    )
    update(
        "timeout_explicit_valid",
        {"prompt": "hello", "auto_resubmit_timeout": 120},
        200,
        lambda body: "auto_resubmit_timeout" in body,
    )
    update(
        "timeout_explicit_invalid",
        {"prompt": "hello", "auto_resubmit_timeout": "bad"},
        400,
        _error("invalid_field_value"),
    )
    update(
        "success_with_content",
        {
            "prompt": "# Hello World",
            "predefined_options": ["Yes", "No"],
            "task_id": "task-42",
        },
        200,
        lambda body: (
            body["status"] == "success"
            and body["has_content"] is True
            and body["prompt_html"] == ""
        ),
    )
    update(
        "empty_prompt",
        {"prompt": "   "},
        200,
        lambda body: body["has_content"] is False,
    )
    return s


def _error(code: str) -> Check:
    return lambda body: body["error"] == code


# ----------------------------------------------------------------------------- GET /api/feedback


def feedback_scripts() -> list[Script]:
    ready = {"user_input": "yes", "selected_options": ["A"], "images": []}
    return [
        one(
            "feedback_waiting",
            [],
            get("read", "/api/feedback"),
            200,
            lambda body: body["status"] == "waiting" and body["feedback"] is None,
            page={"prompt": "route test", "task_id": "rt-base", "feedback": None},
        ),
        Script(
            "feedback_ready_once",
            page={"prompt": "route test", "task_id": "rt-base", "feedback": ready},
        )
        .send(
            get("first", "/api/feedback"),
            200,
            lambda body: (
                body["status"] == "success" and body["feedback"]["user_input"] == "yes"
            ),
        )
        .send(
            get("second", "/api/feedback"),
            200,
            lambda body: body["status"] == "waiting",
        ),
    ]


# ----------------------------------------------------------------------------- GET /api/tasks


def list_scripts() -> list[Script]:
    # The route sweeps answered tasks older than 10 seconds, and not twice within 30 seconds. The
    # clock moves only here, so each request names the time it is sent at.
    sweep = Script("tasks_list_sweep")
    sweep.queue(add("done-1", "p"), complete("done-1", answer("first")))
    sweep.send(get("at_0", "/api/tasks"), 200)
    sweep.queue(advance(9))
    sweep.send(get("at_9", "/api/tasks"), 200)
    sweep.queue(advance(2))
    sweep.send(get("at_11", "/api/tasks"), 200)
    sweep.queue(advance(29))
    sweep.send(get("at_40", "/api/tasks"), 200)
    sweep.queue(add("done-2", "p"), complete("done-2", answer("second")), advance(15))
    sweep.send(get("at_55", "/api/tasks"), 200)
    sweep.queue(advance(16))
    sweep.send(get("at_71", "/api/tasks"), 200)
    # A sweep that runs sees a young answer and keeps it.
    sweep.queue(advance(29), add("done-3", "p"), complete("done-3", answer("third")))
    sweep.queue(advance(2))
    sweep.send(get("at_102", "/api/tasks"), 200)
    sweep.queue(advance(31))
    sweep.send(get("at_133", "/api/tasks"), 200)
    return [
        one(
            "tasks_list_with_tasks",
            [add("t1", "hello world test prompt", timeout=120)],
            get("list", "/api/tasks"),
            200,
            lambda body: (
                body["success"] is True
                and len(body["tasks"]) == 1
                and body["tasks"][0]["task_id"] == "t1"
            ),
        ),
        sweep,
    ]


# ----------------------------------------------------------------------------- POST /api/tasks


def create_script() -> Script:
    s = Script("tasks_create", max_tasks=100)
    s.queue(add("dup", "taken"))

    def make(request_id: str, body: Any, status: int, check: Check | None = None):
        s.send(json_request(request_id, "/api/tasks", body), status, check)

    s.send(raw_json("invalid_json", "/api/tasks", "not json"), 400)
    s.send(raw_json("non_dict_body", "/api/tasks", json.dumps([1, 2])), 400)
    make(
        "missing_task_id",
        {"prompt": "test"},
        400,
        lambda body: "task_id" in body["error"],
    )
    make("empty_task_id", {"task_id": "   ", "prompt": "test"}, 400)
    make(
        "missing_prompt", {"task_id": "t1"}, 400, lambda body: "prompt" in body["error"]
    )
    make("non_string_prompt", {"task_id": "t1", "prompt": 123}, 400)
    make(
        "options_non_list",
        {"task_id": "t1", "prompt": "p", "predefined_options": "str"},
        400,
    )
    make(
        "options_non_string_element",
        {"task_id": "t1", "prompt": "p", "predefined_options": [1]},
        400,
    )
    make(
        "options_none_allowed",
        {"task_id": "t2", "prompt": "p", "predefined_options": None},
        200,
    )
    make(
        "timeout_none",
        {"task_id": "t1", "prompt": "p", "auto_resubmit_timeout": None},
        400,
    )
    make(
        "timeout_bool",
        {"task_id": "t1", "prompt": "p", "auto_resubmit_timeout": True},
        400,
    )
    make(
        "timeout_non_numeric",
        {"task_id": "t1", "prompt": "p", "auto_resubmit_timeout": "bad"},
        400,
    )
    make(
        "create_success",
        {
            "task_id": "new-task",
            "prompt": "do something",
            "predefined_options": ["A", "B"],
            "auto_resubmit_timeout": 120,
        },
        200,
        lambda body: body["success"] is True and body["task_id"] == "new-task",
    )
    make("create_fails_409", {"task_id": "dup", "prompt": "test"}, 409)
    make("alias_id_and_message", {"id": "alias-t", "message": "alias prompt"}, 200)
    make("alias_timeout", {"task_id": "t-alias", "prompt": "p", "timeout": 60}, 200)
    make(
        "options_with_empty_strings_cleaned",
        {"task_id": "t-clean", "prompt": "p", "options": ["valid", "  ", ""]},
        200,
    )
    make(
        "defaults_non_list",
        {
            "task_id": "td-1",
            "prompt": "p",
            "predefined_options": ["A", "B"],
            "predefined_options_defaults": "true",
        },
        400,
        lambda body: "predefined_options_defaults" in body["error"],
    )
    make(
        "defaults_mixed_types_normalized",
        {
            "task_id": "td-2",
            "prompt": "p",
            "predefined_options": ["a", "b", "c", "d", "e", "f", "g", "h"],
            "predefined_options_defaults": [
                True,
                1,
                "yes",
                "selected",
                0,
                "no",
                None,
                ["x"],
            ],
        },
        200,
    )
    make(
        "defaults_too_long_truncated",
        {
            "task_id": "td-3",
            "prompt": "p",
            "predefined_options": ["a", "b"],
            "predefined_options_defaults": [True, False, True, False],
        },
        200,
    )
    make(
        "defaults_too_short_padded_with_false",
        {
            "task_id": "td-4",
            "prompt": "p",
            "predefined_options": ["a", "b", "c", "d"],
            "predefined_options_defaults": [True],
        },
        200,
    )
    make(
        "defaults_omitted_keeps_none",
        {"task_id": "td-5", "prompt": "p", "predefined_options": ["a", "b"]},
        200,
    )
    return s


# ----------------------------------------------------------------------------- the task sub-routes


def detail_script() -> Script:
    s = Script("tasks_detail")
    s.queue(add("detail-1", "test prompt", options=["A", "B"], timeout=120))
    s.send(
        get("found", "/api/tasks/detail-1"),
        200,
        lambda body: (
            body["success"] is True
            and body["task"]["task_id"] == "detail-1"
            and "remaining_time" in body["task"]
            and "deadline" in body["task"]
            and "server_time" in body
        ),
    )
    s.send(get("not_found", "/api/tasks/nonexistent"), 404)
    return s


def activate_script() -> Script:
    s = Script("tasks_activate")
    s.queue(add("task-1", "p"))
    s.send(
        post("success", "/api/tasks/task-1/activate"),
        200,
        lambda body: body["success"] is True and body["active_task_id"] == "task-1",
    )
    s.send(post("fails_400", "/api/tasks/bad-task/activate"), 400)
    return s


def close_script() -> Script:
    s = Script("tasks_close")
    s.queue(add("task-x", "p"), activate("task-x"))
    s.send(
        post("close_success", "/api/tasks/task-x/close"),
        200,
        lambda body: body["success"] is True and "skipped" not in body,
    )
    s.send(
        post("not_found_404", "/api/tasks/ghost/close"),
        404,
        lambda body: body["success"] is False and "不存在" in body["error"],
    )
    s.queue(add("completed-task", "p"), complete("completed-task", answer("kept")))
    s.send(
        post("completed_task_skips_remove", "/api/tasks/completed-task/close"),
        200,
        lambda body: (
            body["success"] is True
            and body.get("skipped") is True
            and body.get("reason") == "task_completed"
        ),
    )
    return s


def task_submit_script() -> Script:
    s = Script("tasks_submit", max_tasks=20)
    s.queue(*[add(f"t{n}", "p") for n in range(1, 12)])

    def text(
        request_id: str,
        task: str,
        options: str,
        status: int,
        check: Check | None = None,
    ):
        s.send(
            form_request(
                request_id,
                f"/api/tasks/{task}/submit",
                [("feedback_text", "x"), ("selected_options", options)],
            ),
            status,
            check,
        )

    def pictured(request_id: str, task: str, label: str, files: list[dict[str, Any]]):
        s.send(
            multipart_request(
                request_id,
                f"/api/tasks/{task}/submit",
                fields=[("feedback_text", label), ("selected_options", "[]")],
                files=files,
            ),
            200,
        )

    s.send(
        form_request(
            "not_found_404",
            "/api/tasks/no-task/submit",
            [("feedback_text", "hello"), ("selected_options", "[]")],
        ),
        404,
    )
    s.send(
        form_request(
            "success_text_only",
            "/api/tasks/t1/submit",
            [("feedback_text", "done"), ("selected_options", '["A","B"]')],
        ),
        200,
        lambda body: body["success"] is True,
    )
    text("invalid_selected_options_json", "t2", "not json", 400)
    text("selected_options_not_list", "t3", '"just a string"', 400)
    text("selected_options_non_string_element", "t4", '[1, "ok"]', 400)
    pictured(
        "image_upload_the_bytes_of_the_test",
        "t5",
        "with img",
        [upload("image_0", b"\x89PNG", "shot.png")],
    )
    pictured(
        "image_upload_a_real_png",
        "t11",
        "with img",
        [upload("image_0", PNG, "shot.png")],
    )
    pictured(
        "image_the_validator_refuses",
        "t6",
        "bad",
        [upload("image_0", b"malicious", "evil.exe")],
    )
    pictured(
        "image_the_test_makes_raise",
        "t7",
        "err",
        [upload("image_0", b"data", "crash.png")],
    )
    s.send(
        form_request(
            "empty_options_cleaned",
            "/api/tasks/t8/submit",
            [("feedback_text", "test"), ("selected_options", '["valid", "  ", ""]')],
        ),
        200,
    )
    pictured(
        "non_image_file_field_skipped",
        "t9",
        "test",
        [upload("attachment_0", b"data", "readme.txt")],
    )
    pictured(
        "image_file_no_filename_skipped", "t10", "test", [upload("image_0", b"", "")]
    )
    return s


def all_scripts() -> list[Script]:
    return [
        *submit_scripts(),
        update_script(),
        *feedback_scripts(),
        *list_scripts(),
        create_script(),
        detail_script(),
        activate_script(),
        close_script(),
        task_submit_script(),
    ]


def main() -> None:
    ui = play_module.new_ui()
    scenarios = []
    for script in all_scripts():
        item = script.scenario()
        output = play_module.play(ui, item)
        script.verify(output)
        scenarios.append({"name": item["name"], "input": item, "output": output})
    data: dict[str, Any] = {"python": sys.version.split()[0], "scenarios": scenarios}
    print({item["name"]: len(item["output"]) for item in scenarios}, file=sys.stderr)
    write_vectors("routes_web_ui", data)


if __name__ == "__main__":
    main()
