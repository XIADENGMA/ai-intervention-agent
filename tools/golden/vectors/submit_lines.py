"""Record how the submit routes store the line breaks of the text a user typed.

The tables are the route cases of `tests/test_user_text_newlines_are_normalized_r1020.py`: the
CR LF that a browser sends from a text field, a lone CR, a mix, and the controls that must not
change (trimming, the other Unicode separators, the picture and the ticks). Both routes are
covered: the task route (`POST /api/tasks/<id>/submit`) and the legacy route
(`POST /api/submit`, as a form, as a form with a file and as a JSON object).

A scenario is one task and one request. The record holds the status, the body, the task that
changed, the active task and the page, so the text that the queue kept and the text that the page
object kept both show. `crates/ai-intervention-agent/tests/submit_routes.rs` plays the same
scripts on the Rust router. The helper table, the sweep and the three cases that read the stored
answer as the agent does are Rust tests in `tests/submit_lines.rs`.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _submit_play as play_module
from _submit_steps import (
    add,
    answer_form,
    json_body,
    legacy_post,
    picture,
    task_post,
)
from _util import write_vectors

TASK = "r1020-task"
SEPARATORS = "a\u2028b\u2029c\u0085d\x0be\x0cf"
MIXED = "  one\r\ntwo\rthree\nfour  \r\n"


def scripted(name: str, steps: list[dict[str, Any]]) -> dict[str, Any]:
    return play_module.scenario(name, steps, max_tasks=100)


def fields(text: str, options: str = "[]") -> list[tuple[str, str]]:
    return [("feedback_text", text), ("selected_options", options)]


def on_the_task_route() -> list[dict[str, Any]]:
    """`TestTheRouteOfThePageStoresPlainLineBreaks`."""
    posts: dict[str, dict[str, Any]] = {
        "the crlf of a browser, multipart": answer_form(
            fields("line one\r\nline two"), multipart=True
        ),
        "the crlf of a browser, urlencoded": answer_form(
            fields("line one\r\nline two")
        ),
        "a lone cr": answer_form(fields("one\rtwo"), multipart=True),
        "all three kinds in one text": answer_form(
            fields("crlf\r\nlone cr\rlf\nend"), multipart=True
        ),
        "blank lines stay as many as they were": answer_form(
            fields("a\r\n\r\n\r\nb"), multipart=True
        ),
        "a cr in front of a crlf": answer_form(fields("a\r\r\nb"), multipart=True),
        "line breaks only": answer_form(fields("\r\n\r\n"), multipart=True),
        "the breaks at the ends are not trimmed": answer_form(
            fields("\r\n  hi  \r\n"), multipart=True
        ),
        "control: the text is not trimmed": answer_form(
            fields("\n  hi  \n"), multipart=True
        ),
        "control: a text with no cr": answer_form(
            fields("tab\there\nlf only, 😀, 中文,  two spaces  "), multipart=True
        ),
        "control: the other line separators": answer_form(
            fields(SEPARATORS), multipart=True
        ),
        "control: the picture and the ticks": picture(
            "image_0", fields=fields("see\nthe picture", '["a", "b"]')
        ),
        "the text next to a picture": picture(
            "image_0", fields=fields("see\r\nthe picture")
        ),
    }
    return [
        scripted(
            f"r1020: the task route, {name}",
            [add(TASK), task_post("post", TASK, spec)],
        )
        for name, spec in posts.items()
    ]


def on_the_legacy_route() -> list[dict[str, Any]]:
    """`TestTheLegacyRouteDoesTheSame`."""
    plain = "tab\there\nlf only, 😀, 中文,  two spaces"
    both = [("task_id", TASK), ("feedback_text", MIXED)]
    posts: dict[str, dict[str, Any]] = {
        "a form with a file": picture("image_0", fields=both),
        "a form without a file, multipart": answer_form(both, multipart=True),
        "a form without a file, urlencoded": answer_form(both),
        "a json object": json_body({"task_id": TASK, "feedback_text": MIXED}),
        "a json object that uses the old name": json_body(
            {"task_id": TASK, "user_input": MIXED}
        ),
        "control: a text with no cr, form with a file": picture(
            "image_0", fields=[("task_id", TASK), ("feedback_text", f" {plain} ")]
        ),
        "control: a text with no cr, form": answer_form(
            [("task_id", TASK), ("feedback_text", f" {plain} ")]
        ),
        "control: a text with no cr, json": json_body(
            {"task_id": TASK, "feedback_text": f" {plain} "}
        ),
        "control: a text with no cr, json with the old name": json_body(
            {"task_id": TASK, "user_input": f" {plain} "}
        ),
        "control: the other line separators": json_body(
            {"task_id": TASK, "feedback_text": "a\u2028b\u2029c\u0085d"}
        ),
        "the answer on the page object": json_body(
            {"task_id": TASK, "feedback_text": "one\r\ntwo"}
        ),
    }
    return [
        scripted(
            f"r1020: the legacy route, {name}",
            [add(TASK), legacy_post("post", spec)],
        )
        for name, spec in posts.items()
    ]


def all_scenarios() -> list[dict[str, Any]]:
    return [*on_the_task_route(), *on_the_legacy_route()]


def main() -> None:
    ui = play_module.new_ui()
    data = play_module.vectors(ui, all_scenarios())
    write_vectors("submit_lines", data)


if __name__ == "__main__":
    main()
