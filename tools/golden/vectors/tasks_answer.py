"""Record vectors for the answer helpers of the two submit routes.

The helpers are Flask code: they read `request` and build a response. The recorder runs them in
a test request context and records the status and the JSON body. Flask sorts the keys of a JSON
body, so the replay compares the bodies with their keys sorted.

The texts that Python takes from the i18n catalog are replaced with `<key>`, because the
catalog belongs to another slice. The replay passes the same text in.
"""

from __future__ import annotations

import io
import itertools
import logging
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from flask import Flask  # noqa: E402

from ai_intervention_agent.web_ui_routes import _task_answer as answer  # noqa: E402
from ai_intervention_agent.web_ui_routes._upload_helpers import (  # noqa: E402
    IMAGE_FIELD_PREFIX,
)

logging.disable(logging.CRITICAL)
answer.msg = lambda key, *args, **kwargs: f"<{key}>"  # ty: ignore[invalid-assignment]
APP = Flask("tasks-answer-vectors")

FILE_FIELDS = [
    [],
    ["image_0"],
    ["image_"],
    ["image_0", "other"],
    ["other", "image_1"],
    ["images"],
    ["Image_1"],
    ["image"],
    ["_image_"],
    ["file"],
    ["\u591a"],
    [" image_0"],
]
FORM_FIELDS = [
    [],
    ["feedback_text"],
    ["selected_options"],
    ["feedback_text", "selected_options"],
    ["Feedback_Text"],
    ["feedback"],
    ["feedback_text "],
    ["other"],
    ["other", "selected_options"],
]
TASK_IDS = ["present", "gone", "", "\u591a", "x" * 300]


class Queue:
    """What `refused_answer_response` needs from a queue: whether a task is still there."""

    def get_task(self, task_id: str) -> Any:
        return object() if task_id == "present" else None


def body_of(response: Any) -> list[Any]:
    reply, status = response
    return [status, reply.get_json()]


def holds_answer(files: list[str], form: list[str]) -> bool:
    data: dict[str, Any] = dict.fromkeys(form, "")
    for name in files:
        data[name] = (io.BytesIO(b"x"), "a.png")
    with APP.test_request_context(method="POST", data=data or None):
        return answer.request_holds_an_answer()


def main() -> None:
    data: dict[str, Any] = {"python": sys.version.split()[0]}
    data["refused"] = []
    for task_id in TASK_IDS:
        with APP.app_context():
            out = body_of(answer.refused_answer_response(Queue(), task_id))  # ty: ignore[invalid-argument-type]
        data["refused"].append({"task_id": task_id, "out": out})
    data["holds_answer"] = [
        {"files": files, "form": form, "out": holds_answer(files, form)}
        for files, form in itertools.product(FILE_FIELDS, FORM_FIELDS)
    ]
    data["no_answer"] = []
    for task_id in [None, "present", ""]:
        with APP.test_request_context(method="POST", data={"x": "y"}):
            out = body_of(answer.no_answer_response(task_id))
        data["no_answer"].append({"task_id": task_id, "out": out})
    data["constants"] = {
        "answer_fields": list(answer.ANSWER_FIELDS),
        "image_prefix": IMAGE_FIELD_PREFIX,
    }
    write_vectors("tasks_answer", data)


if __name__ == "__main__":
    main()
