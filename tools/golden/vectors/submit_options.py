"""Record how `POST /api/submit` and the task route read the options that a user ticked.

The tables are the route cases of three Python files:
`tests/test_submit_selected_options_unreadable_r799.py` (a `selected_options` text that cannot be
read, in the three encodings of a form, and the task route that answers `400`),
`tests/test_cut_option_can_be_ticked_r858.py` (an option that the server cut and marked comes back
whole, and one that nobody stored does not) and
`tests/test_submit_selected_options_validation.py` (the shapes of `selected_options` in a JSON
body and in a form). The rules of the helper functions are tested directly in
`crates/ai-intervention-agent/tests/submit_options.rs`.

A scenario is the queue that the test builds and one request. The record holds the status, the
body, the tasks that changed, the status changes, the active task and the page, so an answer that
lost an option shows in the result of the task.

`crates/ai-intervention-agent/tests/submit_routes.rs` plays the same scripts on the Rust router.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _submit_play as play_module
from _submit_steps import (
    MULTIPART_TYPE,
    add,
    answer_form,
    json_body,
    legacy_post,
    task_post,
)
from _tasks_write_steps import file, multipart_request
from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent.server_config import (  # noqa: E402
    MAX_OPTION_LENGTH,
    MAX_STORED_OPTION_LENGTH,
    validate_input_with_defaults,
)

PNG32 = b"\x89PNG\r\n\x1a\n" + b"\x00" * 32
SHORT = "short option"


def scripted(name: str, steps: list[dict[str, Any]]) -> dict[str, Any]:
    return play_module.scenario(name, steps, max_tasks=100)


def legacy(request_id: str, spec: dict[str, Any]) -> dict[str, Any]:
    """The tests of these files send no `Accept-Language`."""
    return legacy_post(request_id, spec, language=None)


def to_task(request_id: str, task_id: str, spec: dict[str, Any]) -> dict[str, Any]:
    return task_post(request_id, task_id, spec, language=None)


def stored(option: str) -> str:
    """The option as the server shows it: what `interactive_feedback` stores."""
    _, options, _ = validate_input_with_defaults("prompt", [option])
    assert len(options) == 1
    return options[0]


def with_a_file(fields: list[tuple[str, str]]) -> dict[str, Any]:
    """A multipart form with the fields and a small PNG in `image_0`."""
    step = multipart_request("x", "/", fields=fields, files=[file("image_0", PNG32)])
    return {"body": step["body"], "content_type": MULTIPART_TYPE}


#: r799, `UNREADABLE`: a text that `json.loads` cannot turn into an array.
UNREADABLE = {
    "nesting deeper than the interpreter allows": "[" * 5000,
    "an integer of more than 4300 digits": "1" * 4301,
    "an array holding such an integer": "[" + "1" * 5000 + "]",
}


def encodings(options: str) -> dict[str, dict[str, Any]]:
    """r799, `_encodings`: the three ways a browser can send the same form."""
    fields = [("feedback_text", "t"), ("selected_options", options)]
    return {
        "urlencoded form": answer_form(fields),
        "multipart form without files": answer_form(fields, multipart=True),
        "multipart form with a file": with_a_file(fields),
    }


def unreadable() -> list[dict[str, Any]]:
    """r799: the legacy route selects nothing, and the task route answers `400`."""
    scripts = []
    tables = {
        **UNREADABLE,
        "a syntax error": "{",
        "a readable array": '["a", "b", "a"]',
        "the largest integer the interpreter reads": "1" * 4300,
    }
    for name, text in tables.items():
        for label, spec in encodings(text).items():
            scripts.append(scripted(f"r799: {name}, {label}", [legacy("post", spec)]))
    for name, text in UNREADABLE.items():
        spec = answer_form([("feedback_text", "t"), ("selected_options", text)])
        scripts.append(
            scripted(
                f"r799: the task route, {name}",
                [
                    add("r799-scoped", "p", options=["x"], timeout=0),
                    to_task("post", "r799-scoped", spec),
                ],
            )
        )
    return scripts


TASK = "r858-task"


def ticked_in(ticked: list[str]) -> dict[str, dict[str, Any]]:
    """r858, `_post`: the three encodings of the ticked options."""
    fields = [
        ("feedback_text", "ticked"),
        ("selected_options", json.dumps(ticked)),
    ]
    return {
        "form": answer_form(fields),
        "multipart": with_a_file(fields),
        "json": json_body({"feedback_text": "ticked", "selected_options": ticked}),
    }


def cut_options() -> list[dict[str, Any]]:
    """r858: a cut option can be ticked on the legacy route, a forged one is dropped."""
    cut = stored("L" * (2 * MAX_OPTION_LENGTH))
    forged = "x" * (MAX_STORED_OPTION_LENGTH + 1)
    scripts = []
    both = [cut, SHORT]
    for label, spec in ticked_in(both).items():
        scripts.append(
            scripted(
                f"r858: ticking the cut option and a short one, {label}",
                [add(TASK, "p", options=both, timeout=300), legacy("post", spec)],
            )
        )
    for label, spec in ticked_in([cut]).items():
        scripts.append(
            scripted(
                f"r858: ticking only the cut option, {label}",
                [add(TASK, "p", options=both, timeout=300), legacy("post", spec)],
            )
        )
    for label, spec in ticked_in([forged, SHORT]).items():
        scripts.append(
            scripted(
                f"r858: a string nobody stored, {label}",
                [add(TASK, "p", options=[SHORT], timeout=300), legacy("post", spec)],
            )
        )
    scripts.append(
        scripted(
            "r858: the task route keeps the cut option",
            [
                add(TASK, "p", options=both, timeout=300),
                to_task("post", TASK, ticked_in(both)["form"]),
            ],
        )
    )
    return scripts


def shapes() -> list[dict[str, Any]]:
    """The route half of `test_submit_selected_options_validation.py`."""
    cases = {
        "a string in a JSON body": json_body(
            {"feedback_text": "hi", "selected_options": "not-a-list"}
        ),
        "an object in a JSON body": json_body(
            {"feedback_text": "hi", "selected_options": {"foo": "bar"}}
        ),
        "nulls and blanks in a JSON body": json_body(
            {
                "feedback_text": "hi",
                "selected_options": [None, "  alpha  ", "", "\t", "beta", None],
            }
        ),
        "a form field that is not JSON": answer_form(
            [("feedback_text", "hi"), ("selected_options", "this-is-not-json")]
        ),
        "a form field that is a JSON object": answer_form(
            [("feedback_text", "hi"), ("selected_options", '{"not":"a list"}')]
        ),
        "duplicates and padding in a JSON body": json_body(
            {
                "feedback_text": "hi",
                "selected_options": ["alpha", "alpha", "  alpha  ", "beta"],
            }
        ),
    }
    return [
        scripted(
            f"validation: {name}",
            [
                add("active", "p", options=["alpha", "beta"], timeout=0),
                legacy("post", spec),
            ],
        )
        for name, spec in cases.items()
    ]


def all_scenarios() -> list[dict[str, Any]]:
    return [*unreadable(), *cut_options(), *shapes()]


def main() -> None:
    ui = play_module.new_ui()
    data = play_module.vectors(ui, all_scenarios())
    write_vectors("submit_options", data)


if __name__ == "__main__":
    main()
