"""Record which requests the two submit routes take as an answer, from the real Flask app.

The tables are the ones of `tests/test_task_submit_needs_an_answer_r912.py` and
`tests/test_files_need_an_image_field_to_count_r1071.py`. A body that holds no answer is sent to
both routes. The recorder also sends the follow-up that must be taken, the same body to a task
that is not there, and the same body to a task that already has an answer. After each request the
record holds the status, the body, the tasks that changed, the status changes that the queue sent
and the page, so a refusal that touched the task or told the queue shows.

`crates/ai-intervention-agent/tests/submit_routes.rs` plays the same scripts on the Rust router.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any
from urllib.parse import urlencode

sys.path.insert(0, str(Path(__file__).parent))

import _submit_play as play_module
from _submit_steps import (
    FORM_TYPE,
    JSON_TYPE,
    MULTIPART_TYPE,
    add,
    answer_form,
    complete,
    json_body,
    legacy_post,
    picture,
    pictures,
    task_post,
)
from _tasks_write_steps import multipart_request
from _util import write_vectors

GOOD_PART = (
    b'--B\r\nContent-Disposition: form-data; name="feedback_text"\r\n\r\n'
    b"the real answer\r\n--B--\r\n"
)
CUT_OFF_BOUNDARY = "multipart/form-data; boundary=B"
REAL_ANSWER = [("feedback_text", "the real answer"), ("selected_options", '["a"]')]

#: Bodies that hold no answer, in the order of `NO_ANSWER` in the test of r912.
NO_ANSWER: dict[str, dict[str, Any]] = {
    "no body": {},
    "answer in the query string only": {
        "query": "?" + urlencode(REAL_ANSWER),
    },
    "json object that holds the answer": json_body(
        {"feedback_text": "the real answer", "selected_options": ["a"]}
    ),
    "json null": {"body": "null", "content_type": JSON_TYPE},
    "json array": {"body": "[]", "content_type": JSON_TYPE},
    "json that does not parse": {
        "body": '{"feedback_text": ',
        "content_type": JSON_TYPE,
    },
    "plain text": {"body": "the real answer", "content_type": "text/plain"},
    "bytes": {"body": b"\x00\x01\x02", "content_type": "application/octet-stream"},
    "urlencoded, empty": {"content_type": FORM_TYPE},
    "urlencoded, no pairs": {"body": "&&&===&", "content_type": FORM_TYPE},
    "urlencoded, other fields only": answer_form(
        [("user_input", "the real answer"), ("text", "x")]
    ),
    "multipart, no boundary": {
        "body": GOOD_PART,
        "content_type": "multipart/form-data",
    },
    "multipart, boundary that does not match": {
        "body": GOOD_PART,
        "content_type": "multipart/form-data; boundary=OTHER",
    },
    "multipart, cut off": {"body": GOOD_PART[:60], "content_type": CUT_OFF_BOUNDARY},
    "multipart, a form with no fields": {
        "body": multipart_request("x", "/")["body"],
        "content_type": MULTIPART_TYPE,
    },
    "multipart, zero bytes": {"content_type": CUT_OFF_BOUNDARY},
    "multipart, only the closing line": {
        "body": "--B--\r\n",
        "content_type": CUT_OFF_BOUNDARY,
    },
    "multipart, other fields only": answer_form(
        [("user_input", "the real answer")], multipart=True
    ),
}

#: `/api/submit` refuses these as well. A JSON object is an answer there.
ALSO_REFUSED_BY_THE_LEGACY_ROUTE = [
    name for name in NO_ANSWER if name != "json object that holds the answer"
]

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

#: What a form that holds an answer is made of, and what the task stores.
ANSWER_FORMS: list[tuple[str, list[tuple[str, str]]]] = [
    ("text only", [("feedback_text", "hello")]),
    ("options only", [("selected_options", '["a", "b"]')]),
    ("both, empty", [("feedback_text", ""), ("selected_options", "[]")]),
    ("no text, one tick", [("feedback_text", ""), ("selected_options", '["a"]')]),
    ("an empty text and nothing else", [("feedback_text", "")]),
    (
        "other fields next to the answer",
        [("feedback_text", "hello"), ("task_id", "x"), ("source", "vscode")],
    ),
]

#: The fields next to a file in a field that is not an image field.
BESIDE_A_FILE: list[tuple[str, list[tuple[str, str]]]] = [
    ("text", [("feedback_text", "hello")]),
    ("options", [("selected_options", '["a"]')]),
    ("both empty", [("feedback_text", ""), ("selected_options", "[]")]),
]


def scripted(name: str, steps: list[dict[str, Any]], **fields: Any) -> dict[str, Any]:
    fields.setdefault("max_tasks", 100)
    return play_module.scenario(name, steps, **fields)


def follow_up(request_id: str, task_id: str) -> dict[str, Any]:
    """The answer that the page sends after a refusal."""
    return task_post(request_id, task_id, answer_form(REAL_ANSWER))


def slug(name: str) -> str:
    return "".join(ch if ch.isalnum() else "-" for ch in name).strip("-")


def refused_bodies() -> list[dict[str, Any]]:
    """r912: every body that holds no answer, on both routes, against three kinds of task."""
    scripts = []
    for name, spec in NO_ANSWER.items():
        steps: list[dict[str, Any]] = [
            add("t1"),
            add("t2"),
            complete("t2", {"user_input": "first", "selected_options": []}),
        ]
        if name in ALSO_REFUSED_BY_THE_LEGACY_ROUTE:
            steps.append(legacy_post("legacy", spec))
        steps += [
            task_post("task", "t1", spec),
            task_post("answered", "t2", spec),
            task_post("missing", "not-there", spec),
            follow_up("follow-up", "t1"),
        ]
        scripts.append(scripted(f"no-answer {name}", steps))
    return scripts


def forms_that_name_the_task() -> dict[str, Any]:
    """r912: a form without an answer does not answer the task it names, either."""
    steps: list[dict[str, Any]] = [add("t1"), add("t2")]
    for name in ("urlencoded, other fields only", "multipart, other fields only"):
        multipart = name.startswith("multipart")
        spec = answer_form(
            [("user_input", "the real answer"), ("text", "x"), ("task_id", "t2")]
            if not multipart
            else [("user_input", "the real answer"), ("task_id", "t2")],
            multipart=multipart,
        )
        steps.append(legacy_post(f"names the task, {name}", spec))
    return scripted("forms that name the task", steps)


def forms_that_hold_an_answer() -> list[dict[str, Any]]:
    """r912: a form with either field answers, on the task route and on the legacy route."""
    task_steps: list[dict[str, Any]] = []
    legacy_steps: list[dict[str, Any]] = []
    for multipart in (False, True):
        kind = "multipart" if multipart else "urlencoded"
        for label, fields in ANSWER_FORMS:
            task_id = f"task-{kind}-{slug(label)}"
            task_steps += [
                add(task_id),
                task_post(
                    f"{kind}, {label}",
                    task_id,
                    answer_form(fields, multipart=multipart),
                ),
            ]
        for label, fields in ANSWER_FORMS[:3]:
            task_id = f"legacy-{kind}-{slug(label)}"
            legacy_steps += [
                add(task_id),
                legacy_post(
                    f"{kind}, {label}",
                    answer_form(
                        [*fields, ("task_id", task_id)],
                        multipart=multipart,
                    ),
                ),
            ]
    return [
        scripted("forms that hold an answer, task route", task_steps),
        scripted("forms that hold an answer, legacy route", legacy_steps),
    ]


def pictures_and_json() -> list[dict[str, Any]]:
    """r912: a picture alone is an answer, a picture next to text is taken with it, and a JSON
    object is an answer on the legacy route only."""
    scripts = [
        scripted(
            "a picture alone",
            [
                add("t1"),
                add("t2"),
                task_post("task", "t1", picture("image_0")),
                legacy_post(
                    "legacy",
                    picture("image_0", fields=[("task_id", "t2")]),
                ),
            ],
        ),
        scripted(
            "a picture next to the text",
            [
                add("t1"),
                task_post(
                    "task",
                    "t1",
                    picture(
                        "image_0",
                        fields=[
                            ("feedback_text", "see the picture"),
                            ("selected_options", "[]"),
                        ],
                    ),
                ),
            ],
        ),
        scripted(
            "a json object on the legacy route",
            [
                add("t1"),
                legacy_post(
                    "answer",
                    json_body({"task_id": "t1", "feedback_text": "from a script"}),
                ),
                legacy_post("missing task", json_body({"task_id": "r912-not-there"})),
            ],
        ),
    ]
    return scripts


def other_checks() -> list[dict[str, Any]]:
    """r912: the older checks of the task route are still where they were."""
    return [
        scripted(
            "options that are not an array",
            [
                add("t1"),
                task_post(
                    "object",
                    "t1",
                    answer_form(
                        [("feedback_text", "x"), ("selected_options", '{"a": 1}')]
                    ),
                ),
            ],
        ),
        scripted(
            "a second answer",
            [
                add("t1"),
                task_post("first", "t1", answer_form([("feedback_text", "first")])),
                task_post("second", "t1", answer_form([("feedback_text", "second")])),
            ],
        ),
    ]


def languages() -> list[dict[str, Any]]:
    """r912 and r1071: the refusal speaks the language that was asked for."""
    steps: list[dict[str, Any]] = [add("t1")]
    for language in ("en", "zh-CN", "zh-TW"):
        steps.append(task_post(f"no body, {language}", "t1", {}, language=language))
        steps.append(
            task_post(f"a photo, {language}", "t1", picture("photo"), language=language)
        )
    return [scripted("languages", steps)]


def not_image_field(index: int, name: str) -> dict[str, Any]:
    """r1071: a file in this field is no answer."""
    file_only = picture(name)
    return scripted(
        f"not an image field {index:02d} {name}",
        [
            add("t1"),
            task_post("task", "t1", file_only),
            legacy_post("legacy", file_only),
            legacy_post(
                "legacy names the task", picture(name, fields=[("task_id", "t1")])
            ),
            task_post("missing", "not-there", file_only),
            task_post("follow-up", "t1", picture("image_0")),
        ],
    )


def several_not_image_fields() -> dict[str, Any]:
    return scripted(
        "several files in fields that are not image fields",
        [
            add("t1"),
            task_post("task", "t1", pictures(["images", "photo", "file"])),
        ],
    )


def image_field(index: int, name: str) -> dict[str, Any]:
    """r1071: a picture alone in this field is an answer, on both routes."""
    return scripted(
        f"image field {index} {name}",
        [
            add("t1"),
            add("t2"),
            task_post("task", "t1", picture(name)),
            legacy_post("legacy", picture(name, fields=[("task_id", "t2")])),
        ],
    )


def picture_among_files() -> list[dict[str, Any]]:
    """r1071: the picture counts wherever it stands among the files, and a file in another
    field next to it is left out."""
    orders = {
        "the picture first": ("image_0", "a", "b"),
        "the picture in the middle": ("a", "image_0", "b"),
        "the picture last": ("a", "b", "image_0"),
    }
    steps: list[dict[str, Any]] = []
    for label, names in orders.items():
        for route in ("task", "legacy"):
            task_id = f"{route}-{slug(label)}"
            spec = pictures(list(names), fields=[("task_id", task_id)])
            steps.append(add(task_id))
            steps.append(
                task_post(f"{route}, {label}", task_id, spec)
                if route == "task"
                else legacy_post(f"{route}, {label}", spec)
            )
    steps += [
        add("beside"),
        task_post(
            "a file next to the picture", "beside", pictures(["image_0", "attachment"])
        ),
    ]
    return [scripted("the picture among the files", steps)]


def files_next_to_an_answer() -> list[dict[str, Any]]:
    """r1071: a file in another field next to an answer is left out, not refused."""
    task_steps: list[dict[str, Any]] = []
    for index, name in enumerate(NOT_IMAGE_FIELDS):
        for label, fields in BESIDE_A_FILE:
            task_id = f"task-{index:02d}-{slug(label)}"
            task_steps += [
                add(task_id),
                task_post(f"{name}, {label}", task_id, picture(name, fields=fields)),
            ]
    legacy_steps: list[dict[str, Any]] = []
    for index, name in enumerate(NOT_IMAGE_FIELDS):
        task_id = f"legacy-{index:02d}"
        legacy_steps += [
            add(task_id),
            legacy_post(
                name,
                picture(
                    name, fields=[("task_id", task_id), ("feedback_text", "hello")]
                ),
            ),
        ]
    return [
        scripted("a file next to an answer, task route", task_steps),
        scripted("a file next to an answer, legacy route", legacy_steps),
    ]


def all_scenarios() -> list[dict[str, Any]]:
    scripts = refused_bodies()
    scripts.append(forms_that_name_the_task())
    scripts += forms_that_hold_an_answer()
    scripts += pictures_and_json()
    scripts += other_checks()
    scripts += languages()
    scripts += [not_image_field(i, name) for i, name in enumerate(NOT_IMAGE_FIELDS)]
    scripts.append(several_not_image_fields())
    scripts += [image_field(i, name) for i, name in enumerate(IMAGE_FIELDS)]
    scripts += picture_among_files()
    scripts += files_next_to_an_answer()
    return scripts


def main() -> None:
    ui = play_module.new_ui()
    data = play_module.vectors(ui, all_scenarios())
    counts = {item["name"]: len(item["output"]) for item in data["scenarios"]}
    print(
        sum(counts.values()), "requests in", len(counts), "scenarios", file=sys.stderr
    )
    write_vectors("submit_answers", data)


if __name__ == "__main__":
    main()
