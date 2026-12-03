"""Record how `POST /api/submit` reads a JSON body and how both submit routes read lone surrogates.

The tables are the ones of `tests/test_submit_json_body_r829.py` and the route half of
`tests/test_lone_surrogates_r845.py`. Each scenario has the two open tasks of r829 (`r829-task`,
the active one, and `r829-other`) or the single task of r845. A body that cannot be read, a text
field that is not text and a null are sent to the legacy route. A lone surrogate comes as an
escape in the JSON of the `selected_options` field, in a JSON body, and as the bytes of a form.

After each request the record holds the status, the body, the tasks that changed, the status
changes, the active task and the page, so a refusal that left a result shows. A request that is
not sent in the tests is not sent here.

`crates/ai-intervention-agent/tests/submit_routes.rs` plays the same scripts on the Rust router.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _submit_play as play_module
from _submit_steps import (
    FORM_TYPE,
    JSON_TYPE,
    MULTIPART_TYPE,
    add,
    answer_form,
    json_body,
    legacy_post,
    task_post,
)
from _tasks_write_steps import file, multipart_request, request
from _util import write_vectors

TASK = "r829-task"
OTHER = "r829-other"
MAX_JSON_NESTING = 32
PNG32 = b"\x89PNG\r\n\x1a\n" + b"\x00" * 32

#: The Python text of the JSON that the tests post: the backslashes are in the text.
SELECTED = '["ok", "a\\ud800b", "\\ud83d\\ude00", "\\udfff"]'


def scripted(name: str, steps: list[dict[str, Any]], **fields: Any) -> dict[str, Any]:
    fields.setdefault("max_tasks", 100)
    return play_module.scenario(name, steps, **fields)


def two_tasks() -> list[dict[str, Any]]:
    """The queue of r829: two open tasks, `TASK` the active one."""
    return [
        add(TASK, "p", options=["x"], timeout=300),
        add(OTHER, "q", options=["y"], timeout=300),
    ]


def one_task(task_id: str) -> list[dict[str, Any]]:
    return [add(task_id, "p", options=["x"], timeout=0)]


def legacy(request_id: str, spec: dict[str, Any]) -> dict[str, Any]:
    """The tests of both files send no `Accept-Language`."""
    return legacy_post(request_id, spec, language=None)


def to_task(request_id: str, task_id: str, spec: dict[str, Any]) -> dict[str, Any]:
    return task_post(request_id, task_id, spec, language=None)


def raw(body: str, content_type: str = JSON_TYPE) -> dict[str, Any]:
    return {"body": body, "content_type": content_type}


def deep_array(levels: int) -> str:
    return "[" * levels + "]" * levels


def deep_object(levels: int) -> str:
    return '{"a":' * levels + "1" + "}" * levels


def form(fields: list[tuple[str, str]]) -> dict[str, Any]:
    return answer_form(fields)


#: r829, `UNREADABLE`: a body that cannot be read ends nothing.
UNREADABLE: dict[str, dict[str, Any]] = {
    "no body at all": {},
    "an empty JSON body": {"content_type": JSON_TYPE},
    "a syntax error": raw('{"feedback_text": '),
    "not JSON at all": raw("not valid json at all"),
    "JSON without the JSON content type": raw('{"feedback_text": "x"}', "text/plain"),
    "an array nested deeper than the limit": raw(deep_array(MAX_JSON_NESTING + 1)),
    "an object nested deeper than the limit": raw(deep_object(MAX_JSON_NESTING + 1)),
    "a JSON string": raw('"x"'),
    "a JSON number": raw("5"),
    "a JSON array": raw('["x"]'),
    "JSON null": raw("null"),
}

#: r829, `NOT_TEXT`: a value of each kind that is not text.
NOT_TEXT: dict[str, Any] = {
    "an integer": 5,
    "a float": 1.5,
    "a boolean": True,
    "a list": ["a"],
    "an object": {"a": 1},
}
TEXT_FIELDS = ["task_id", "feedback_text", "user_input"]


def unreadable_bodies() -> list[dict[str, Any]]:
    return [
        scripted(
            f"unreadable: {name}",
            [*two_tasks(), legacy("post", spec)],
        )
        for name, spec in UNREADABLE.items()
    ]


def fields_that_are_not_text() -> dict[str, Any]:
    steps: list[dict[str, Any]] = two_tasks()
    for field in TEXT_FIELDS:
        for kind, value in NOT_TEXT.items():
            body = {"feedback_text": "t", field: value}
            steps.append(legacy(f"{field} is {kind}", json_body(body)))
    for field in TEXT_FIELDS:
        steps.append(legacy(f"only {field} is a list", json_body({field: ["a"]})))
    steps.append(
        legacy(
            "every wrong field, out of order",
            json_body({"user_input": 1, "task_id": [], "feedback_text": {"a": 1}}),
        )
    )
    steps.append(
        legacy(
            "the value is not echoed",
            json_body({"feedback_text": ["pa55word-the-user-typed"]}),
        )
    )
    return scripted("a text field that is not text", steps)


def nulls() -> list[dict[str, Any]]:
    cases: dict[str, dict[str, Any]] = {
        "a null text": {"task_id": OTHER, "feedback_text": None},
        "a null task id": {"task_id": None, "feedback_text": "hi"},
        "a null feedback text next to the old name": {
            "task_id": OTHER,
            "feedback_text": None,
            "user_input": "legacy",
        },
        "every field null": {
            "task_id": None,
            "feedback_text": None,
            "user_input": None,
            "selected_options": None,
            "images": None,
        },
    }
    return [
        scripted(f"null: {name}", [*two_tasks(), legacy("post", json_body(body))])
        for name, body in cases.items()
    ]


def unchanged() -> list[dict[str, Any]]:
    """r829, `TestWhatDoesNotChange`."""
    cases: dict[str, list[dict[str, Any]]] = {
        "a complete object": [
            legacy(
                "post",
                json_body(
                    {
                        "task_id": f"  {OTHER}  ",
                        "feedback_text": "  looks good  ",
                        "selected_options": ["y", " y ", "", "z"],
                        "images": [{"data": "AAAA", "mime_type": "image/png"}],
                    }
                ),
            )
        ],
        "an empty object": [legacy("post", json_body({}))],
        "the old name for the text": [
            legacy("old name", json_body({"task_id": TASK, "user_input": "old name"})),
            legacy(
                "both names",
                json_body({"task_id": OTHER, "user_input": "old", "feedback_text": ""}),
            ),
        ],
        "a number for selected options": [
            legacy("post", json_body({"selected_options": 5, "images": "nope"}))
        ],
        "an unknown task id": [
            legacy("post", json_body({"task_id": "nope", "feedback_text": "x"}))
        ],
        "a form": [
            legacy(
                "post",
                form(
                    [
                        ("task_id", OTHER),
                        ("feedback_text", "from a form"),
                        ("selected_options", '["y"]'),
                    ]
                ),
            )
        ],
        "a multipart form with a file": [
            legacy(
                "post",
                {
                    "body": multipart_request(
                        "x",
                        "/",
                        fields=[
                            ("task_id", OTHER),
                            ("feedback_text", "with a picture"),
                        ],
                        files=[file("image_0", PNG32)],
                    )["body"],
                    "content_type": MULTIPART_TYPE,
                },
            )
        ],
        "a form whose text looks like json": [
            legacy(
                "post",
                form([("task_id", OTHER), ("feedback_text", '{"a": [1, 2]}')]),
            )
        ],
        "an object exactly at the depth limit": [
            legacy(
                "post",
                raw(
                    '{"feedback_text": "deep", "extra": '
                    + deep_array(MAX_JSON_NESTING - 1)
                    + "}"
                ),
            )
        ],
    }
    return [
        scripted(f"unchanged: {name}", [*two_tasks(), *steps])
        for name, steps in cases.items()
    ]


def surrogates() -> list[dict[str, Any]]:
    """r845, `TestSubmitRoutes`."""
    task_id = "r845-task"
    answer = form([("feedback_text", "hi"), ("selected_options", SELECTED)])
    scripts = [
        scripted(
            "surrogates: the task route keeps text that can be encoded",
            [
                *one_task(task_id),
                to_task("submit", task_id, answer),
                request("poll", f"/api/tasks/{task_id}", method="GET"),
                request("poll again", f"/api/tasks/{task_id}", method="GET"),
            ],
        ),
        scripted(
            "surrogates: the legacy route, no task in the queue",
            [legacy("submit", answer)],
        ),
        scripted(
            "surrogates: the legacy route, one task",
            [*one_task(task_id), legacy("submit", answer)],
        ),
        scripted(
            "surrogates: the legacy route with a JSON body",
            [
                *one_task(task_id),
                legacy(
                    "submit",
                    raw(
                        '{"feedback_text": "a\\ud800b", "selected_options": ["\\udc00", "ok"],'
                        ' "images": [{"data": "QUJD", "filename": "\\udfff.png"}]}'
                    ),
                ),
            ],
        ),
    ]
    unreadable_options = {
        "a syntax error": "{",
        "text": "not json",
        "a 5000-digit integer": "[1" + "0" * 5000 + "]",
        "too deep": "[" * 100 + "]" * 100,
        "a scalar": "5",
        "an object": "{}",
    }
    for label, text in unreadable_options.items():
        scripts.append(
            scripted(
                f"surrogates: the legacy route selects nothing for {label}",
                [
                    *one_task(task_id),
                    legacy(
                        "submit",
                        form([("feedback_text", "t"), ("selected_options", text)]),
                    ),
                ],
            )
        )
    scripts += [
        scripted(
            "surrogates: a form text field cannot carry one",
            [
                *one_task(task_id),
                to_task(
                    "submit",
                    task_id,
                    {
                        "body": "feedback_text=a%ED%A0%80b&selected_options=%5B%5D",
                        "content_type": FORM_TYPE,
                    },
                ),
            ],
        ),
        scripted(
            "surrogates: an array of only surrogates",
            [
                *one_task(task_id),
                to_task(
                    "submit",
                    task_id,
                    form(
                        [
                            ("feedback_text", ""),
                            ("selected_options", '["\\ud800", "\\udc00"]'),
                        ]
                    ),
                ),
            ],
        ),
        scripted(
            "surrogates: a document over the depth bound is refused by the task route",
            [
                *one_task(task_id),
                to_task(
                    "submit",
                    task_id,
                    form(
                        [
                            ("feedback_text", "t"),
                            ("selected_options", "[" * 100 + "]" * 100),
                        ]
                    ),
                ),
            ],
        ),
        scripted(
            "surrogates: the task route refuses a syntax error and a non-array",
            [
                *one_task(task_id),
                *[
                    to_task(
                        f"submit {index}",
                        task_id,
                        form([("feedback_text", "t"), ("selected_options", text)]),
                    )
                    for index, text in enumerate(("{", "not json", '{"a": 1}', "5"))
                ],
            ],
        ),
    ]
    return scripts


def all_scenarios() -> list[dict[str, Any]]:
    scripts = unreadable_bodies()
    scripts.append(fields_that_are_not_text())
    scripts += nulls()
    scripts += unchanged()
    scripts += surrogates()
    return scripts


def main() -> None:
    ui = play_module.new_ui()
    data = play_module.vectors(ui, all_scenarios())
    write_vectors("submit_json", data)


if __name__ == "__main__":
    main()
