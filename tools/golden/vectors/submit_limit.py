"""Record where the task route starts to refuse an answer text, in bytes.

The tables are the route cases of
`tests/test_the_answer_counter_counts_bytes_against_the_servers_limit_r1037.py`: a text field of
exactly 500,000 bytes is taken and one byte more is a `413 payload_too_large`, the limit counts
bytes and not characters, and a text with every kind of line break and character, sized so that
the field in the body of a browser has exactly `limit - 1`, `limit` and `limit + 1` bytes, is
taken twice and refused once.

A scenario is one task and the requests that the test sends to it. The record holds the status,
the body, the task that changed and the active task, so a refusal that left the task open shows.
`crates/ai-intervention-agent/tests/submit_routes.rs` plays the same scripts on the Rust router.
The counter that shows the same limit is checked in
`crates/aiia-ui-core/tests/answer_counter.rs`.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _submit_play as play_module
from _submit_steps import MULTIPART_TYPE, add, task_post
from _tasks_write_steps import BOUNDARY, repeat
from _util import write_vectors

TASK = "r1037-task"
LIMIT = 500_000

#: The text of `_BODY_SCRIPT`, which a browser sends with every line break as CR LF.
BASE = "first line\nsecond line \u00e9 \u4e2d \U0001f600\n\nlast line"


def scripted(name: str, steps: list[dict[str, Any]]) -> dict[str, Any]:
    return play_module.scenario(name, steps, max_tasks=100)


def field(*chunks: Any) -> dict[str, Any]:
    """The multipart body of the page: the text, then the ticked options, as a browser writes it."""
    head = (
        f'--{BOUNDARY}\r\nContent-Disposition: form-data; name="feedback_text"\r\n\r\n'
    )
    tail = (
        f"\r\n--{BOUNDARY}\r\n"
        'Content-Disposition: form-data; name="selected_options"\r\n\r\n'
        f"[]\r\n--{BOUNDARY}--\r\n"
    )
    return {"body": [head, *chunks, tail], "content_type": MULTIPART_TYPE}


def post(request_id: str, *chunks: Any) -> dict[str, Any]:
    return task_post(request_id, TASK, field(*chunks))


def at_the_limit() -> list[dict[str, Any]]:
    """`test_a_field_of_exactly_the_limit_is_taken_and_one_byte_more_is_not` and
    `test_the_limit_is_bytes_not_characters`."""
    return [
        scripted(
            "r1037: one byte over the limit is refused and the limit is taken",
            [
                add(TASK),
                post("refused", repeat("x", LIMIT + 1)),
                post("taken", repeat("x", LIMIT)),
            ],
        ),
        scripted(
            "r1037: the limit is bytes, not characters",
            [
                add(TASK),
                post("refused", repeat("\u00e9", LIMIT // 2 + 1)),
                post("taken", repeat("\u00e9", LIMIT // 2)),
            ],
        ),
    ]


def sized_texts() -> list[dict[str, Any]]:
    """`test_the_counter_turns_red_exactly_where_the_server_starts_to_refuse`: the field has
    `target` bytes, every line break as CR LF."""
    on_the_wire = BASE.replace("\n", "\r\n").encode("utf-8")
    scripts = []
    for label, target in (
        ("one byte under the limit", LIMIT - 1),
        ("exactly the limit", LIMIT),
        ("one byte over the limit", LIMIT + 1),
    ):
        padding = target - len(on_the_wire)
        assert padding > 0
        scripts.append(
            scripted(
                f"r1037: a browser text of {label}",
                [
                    add(TASK),
                    post("post", BASE.replace("\n", "\r\n"), repeat("x", padding)),
                ],
            )
        )
    return scripts


def all_scenarios() -> list[dict[str, Any]]:
    return [*at_the_limit(), *sized_texts()]


def main() -> None:
    ui = play_module.new_ui()
    data = play_module.vectors(ui, all_scenarios())
    write_vectors("submit_limit", data)


if __name__ == "__main__":
    main()
