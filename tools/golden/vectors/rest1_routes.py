"""Record the two answer routes for the tests of the first answer, the accepted answer and the places.

The requests are the ones of `tests/test_first_answer_wins_r851.py`
(`TestBothRoutesKeepTheFirstAnswer`), `tests/test_submit_answer_must_be_accepted_r846.py` and
`tests/test_answered_tasks_take_no_place_r1009.py` (`TestThroughTheRoutes`), with their values.
`_submit_play` plays them on `WebFeedbackUI` and records, after each request, the status, the
headers, the body, the tasks, the status changes that the queue sent and the page. A refusal that
touched the task, told the queue or left an answer on the page therefore shows.

The three legacy tests of r846 patch `TaskQueue.complete_task` on the live queue so that it removes
the task and says no. A script cannot do that to the Rust queue, and Python does not need it: the
task goes away when the handler first reads the form (`remove_when_read`), which is what the
cleanup does to a task while a slow client is still sending. The three task route tests that
remove a task use that same hook on the body. The task route looks the task up before it reads the
form, so there `complete_task` is what refuses. The legacy route reads the form first, so there the
lookup refuses and `complete_task` is not called. Both answer 404 and leave nothing behind. The
scripts of the legacy route also record the cases where the task is not named, and what the wire
shows when the active task goes away while the form is read.

`crates/ai-intervention-agent/tests/rest1_routes.rs` plays the same scripts on the Rust router.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _submit_play as play_module
from _submit_steps import FORM_TYPE, add, answer_form, legacy_post, task_post
from _tasks_write_steps import file, json_request, multipart_request, request
from _util import write_vectors

from ai_intervention_agent.i18n import msg

KEY = "feedback.alreadyAnswered"
LANGUAGES = ("en", "zh-CN", "zh-TW")

#: `FORM` of the test of r846.
FORM = {
    "body": "feedback_text=hello&selected_options=%5B%22x%22%5D",
    "content_type": FORM_TYPE,
}
#: `png` of the test of r846.
PNG = b"\x89PNG\r\n\x1a\n" + b"\x00" * 32


def scripted(name: str, steps: list[dict[str, Any]], **fields: Any) -> dict[str, Any]:
    fields.setdefault("max_tasks", 100)
    return play_module.scenario(name, steps, **fields)


def to_task(
    request_id: str,
    task_id: str,
    spec: dict[str, Any],
    language: str | None = None,
) -> dict[str, Any]:
    """A request to the task route. The tests send no language unless they say so."""
    return task_post(request_id, task_id, spec, language=language)


def to_legacy(
    request_id: str, spec: dict[str, Any], language: str | None = None
) -> dict[str, Any]:
    return legacy_post(request_id, spec, language=language)


def text_form(text: str, task_id: str | None = None) -> dict[str, Any]:
    """The form of `answer_through_the_task_route`, and of the legacy route with a `task_id`."""
    fields = [("feedback_text", text), ("selected_options", "[]")]
    if task_id is not None:
        fields.insert(0, ("task_id", task_id))
    return answer_form(fields)


def removing(step: dict[str, Any], task_id: str) -> dict[str, Any]:
    """The same request, with the task removed the moment the handler first reads the body."""
    return {**step, "remove_when_read": task_id}


def remove(task_id: str) -> dict[str, Any]:
    return {"op": "remove", "task_id": task_id}


def activate(task_id: str) -> dict[str, Any]:
    return {"op": "activate", "task_id": task_id}


def watching(spec: dict[str, Any], *task_ids: str) -> dict[str, Any]:
    """The spec of a request that also shows these tasks in the record."""
    return {**spec, "watch": list(task_ids)}


# ----------------------------------------------------------------------------- r851


def first_answer_wins() -> list[dict[str, Any]]:
    """The routes of r851: the second answer is a 409 and the first one stays."""
    refusals: list[dict[str, Any]] = []
    for language in (*LANGUAGES, None):
        label = language or "no header"
        refusals += [
            to_task(f"task route, {label}", "t1", text_form("second"), language),
            to_legacy(
                f"legacy route, {label}", text_form("second", "t1"), language=language
            ),
        ]
    return [
        scripted(
            "r851_the_second_answer_is_a_409_and_the_first_stays_task_route",
            [
                add("t1"),
                to_task("first", "t1", text_form("first")),
                to_task("second", "t1", watching(text_form("second"), "t1"), "en"),
            ],
        ),
        scripted(
            "r851_the_second_answer_is_a_409_and_the_first_stays_legacy_route",
            [
                add("t1"),
                to_legacy("first", text_form("first", "t1")),
                to_legacy(
                    "second", watching(text_form("second", "t1"), "t1"), language="en"
                ),
            ],
        ),
        scripted(
            "r851_the_other_route_cannot_answer_a_second_time_either",
            [
                add("t1"),
                add("t2"),
                to_task("task route first", "t1", text_form("first")),
                to_legacy("legacy route second", text_form("second", "t1")),
                to_legacy("legacy route first", text_form("first", "t2")),
                to_task(
                    "task route second",
                    "t2",
                    watching(text_form("second"), "t1", "t2"),
                ),
            ],
        ),
        scripted(
            "r851_the_refusal_speaks_the_visitors_language",
            [add("t1"), to_task("first", "t1", text_form("first")), *refusals],
        ),
        scripted(
            "r851_a_refused_answer_is_not_left_for_the_legacy_getter",
            [
                add("t1"),
                to_legacy("first", text_form("first", "t1")),
                to_legacy("second", text_form("second", "t1")),
                request("getter", "/api/feedback", method="GET"),
                request("getter again", "/api/feedback", method="GET"),
            ],
        ),
        scripted(
            "r851_answering_a_task_nobody_answered_is_unchanged",
            [add("t1"), to_task("only", "t1", watching(text_form("only"), "t1"))],
        ),
    ]


def the_three_languages() -> dict[str, str]:
    """The test of r851 that the three languages say it in their own words."""
    texts = {language: msg(KEY, lang=language) for language in LANGUAGES}
    assert KEY not in texts.values()
    assert len(set(texts.values())) == len(LANGUAGES)
    return texts


# ----------------------------------------------------------------------------- r846


def multipart_with_an_image() -> dict[str, Any]:
    step = multipart_request(
        "x",
        "/",
        fields=[("feedback_text", "hello"), ("selected_options", "[]")],
        files=[file("image_0", PNG, filename="a.png")],
    )
    return {"body": step["body"], "content_type": step["headers"]["Content-Type"]}


def with_the_option(task_id: str) -> dict[str, Any]:
    """The task of the test of r846: a prompt, one option and no countdown."""
    return add(task_id, "p", options=["x"])


def accepted_answer() -> list[dict[str, Any]]:
    """The cases of r846 for the task route."""
    return [
        scripted(
            "r846_a_task_removed_while_the_form_is_read_is_a_404",
            [
                with_the_option("t1"),
                removing(
                    to_task("removed while read", "t1", watching(FORM, "t1")), "t1"
                ),
            ],
        ),
        scripted(
            "r846_the_task_is_gone_beforehand",
            [
                with_the_option("t1"),
                remove("t1"),
                to_task("gone", "t1", watching(text_form("hello"), "t1")),
            ],
        ),
        scripted(
            "r846_multipart_with_an_image_is_answered_the_same_way",
            [
                with_the_option("t1"),
                removing(
                    to_task(
                        "removed while read",
                        "t1",
                        watching(multipart_with_an_image(), "t1"),
                    ),
                    "t1",
                ),
            ],
        ),
        scripted(
            "r846_a_task_that_is_still_there_is_answered_and_completed",
            [with_the_option("t1"), to_task("answered", "t1", watching(FORM, "t1"))],
        ),
        scripted(
            "r846_a_task_removed_while_the_form_is_read_leaves_the_next_one_waiting",
            [
                with_the_option("t1"),
                add("t2"),
                removing(to_task("removed while read", "t1", FORM), "t1"),
                to_task("the next one", "t2", text_form("hello")),
            ],
        ),
    ]


def accepted_answer_on_the_legacy_route() -> list[dict[str, Any]]:
    """The cases of r846 for `/api/submit`."""
    return [
        scripted(
            "r846_legacy_a_task_removed_while_the_form_is_read_is_a_404",
            [
                with_the_option("t1"),
                removing(
                    to_legacy(
                        "removed while read",
                        watching(text_form("hello", "t1"), "t1"),
                    ),
                    "t1",
                ),
            ],
        ),
        scripted(
            "r846_legacy_the_task_is_gone_beforehand",
            [
                with_the_option("t1"),
                remove("t1"),
                to_legacy("gone", text_form("hello", "t1")),
            ],
        ),
        scripted(
            "r846_legacy_a_task_that_is_there_is_answered_and_completed",
            [
                with_the_option("t1"),
                to_legacy("answered", watching(text_form("hello", "t1"), "t1")),
            ],
        ),
        scripted(
            "r846_legacy_the_active_task_is_answered_when_no_task_is_named",
            [
                with_the_option("t1"),
                activate("t1"),
                to_legacy("answered", watching(text_form("hello"), "t1")),
            ],
        ),
        scripted(
            "r846_legacy_the_only_task_goes_away_while_the_form_is_read",
            [
                with_the_option("t1"),
                activate("t1"),
                removing(to_legacy("removed while read", text_form("hello")), "t1"),
            ],
        ),
        scripted(
            "r846_legacy_the_active_task_is_replaced_while_the_form_is_read",
            [
                with_the_option("t1"),
                add("t2"),
                activate("t1"),
                removing(
                    to_legacy(
                        "removed while read", watching(text_form("hello"), "t1", "t2")
                    ),
                    "t1",
                ),
            ],
        ),
    ]


# ----------------------------------------------------------------------------- r1009


def create(request_id: str, task_id: str) -> dict[str, Any]:
    """`create` of the test of r1009."""
    return json_request(
        request_id,
        "/api/tasks",
        {"task_id": task_id, "prompt": "p", "auto_resubmit_timeout": 600},
    )


def places_through_the_routes() -> list[dict[str, Any]]:
    answer = to_task("answer a", "a", text_form("yes"))
    return [
        scripted(
            "r1009_a_question_after_an_answer_is_taken",
            [
                *[create(f"create {name}", name) for name in ("a", "b", "c", "d")],
                answer,
                create("create d again", "d"),
                create("create e", "e"),
            ],
            max_tasks=3,
        ),
        scripted(
            "r1009_the_mcp_side_can_still_read_the_answer",
            [
                *[create(f"create {name}", name) for name in ("a", "b", "c")],
                answer,
                create("create d", "d"),
                request("details", "/api/tasks/a", method="GET"),
            ],
            max_tasks=3,
        ),
    ]


def scenarios() -> list[dict[str, Any]]:
    return [
        *first_answer_wins(),
        *accepted_answer(),
        *accepted_answer_on_the_legacy_route(),
        *places_through_the_routes(),
    ]


def main() -> None:
    texts = the_three_languages()
    ui = play_module.new_ui()
    data = play_module.vectors(ui, scenarios())
    data["constants"] = {"alreadyAnswered": texts}
    requests = sum(len(item["output"]) for item in data["scenarios"])
    print(requests, "requests in", len(data["scenarios"]), "scenarios", file=sys.stderr)
    write_vectors("rest1_routes", data)


if __name__ == "__main__":
    main()
