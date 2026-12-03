"""Record random bodies on the write routes, from the real Flask app.

Every scenario has its own seed, so each run makes the same bodies. Most bodies hold the keys of
the route with values of the right type. The rest hold a value of any type, a key the route does
not know, a text with one or two characters changed, or a content type the route does not take.
`tasks_write_routes.py` and `tasks_write_feedback.py` walk the same routes by hand.

A number in a body stays under 2**53, and a text with an edit never builds a number or an escape
that the Rust parser refuses (decision D1): a run of 19 digits, an exponent of three digits, or a
lone surrogate.

`crates/ai-intervention-agent/tests/tasks_write_routes.rs` plays the same scripts on the Rust
router.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_write_play as play_module
import _uploads_images as pics
from _tasks_write_gen import BOOLS, GOOD_IMAGES, Gen, document
from _tasks_write_steps import (
    JSON_TYPE,
    file,
    form_request,
    j,
    multipart_request,
    request,
)
from _util import write_vectors

FIELD_NAMES = ["image_0", "image_1", "image_2", "photo", "file", "images", "IMAGE_0"]
PLAIN_HEADER = re.compile(r"[\x20-\x7e\u00a0-\U0010ffff]*")
GOOD_FILE_NAMES = [
    name
    for name in pics.NAMES
    if '"' not in name and "\\" not in name and PLAIN_HEADER.fullmatch(name)
]
GOOD_MIMES = [
    mime for mime in pics.MIMES if mime is None or PLAIN_HEADER.fullmatch(mime)
]


def send(
    request_id: str, path: str, gen: Gen, value: Any, **fields: Any
) -> dict[str, Any]:
    return request(
        request_id,
        path,
        body=document(gen, value),
        content_type=gen.media_type(),
        headers=gen.language(),
        **fields,
    )


def with_extras(gen: Gen, body: dict[str, Any]) -> dict[str, Any]:
    if gen.chance(0.2):
        body[gen.word() + "_extra"] = gen.value()
    return body


def create_body(gen: Gen, n: int, known: list[str]) -> dict[str, Any]:
    body: dict[str, Any] = {}
    if gen.chance(0.92):
        kind = gen.between(0, 19)
        if kind < 15:
            name = f"c{n}"
        elif kind < 17 and known:
            name = gen.pick(known)
        else:
            name = gen.field(gen.identifier, 0.4)
        body[gen.pick(["task_id"] * 5 + ["id"])] = name
        if isinstance(name, str):
            known.append(name)
    if gen.chance(0.95):
        body[gen.pick(["prompt"] * 5 + ["message"])] = gen.field(gen.words, 0.1)
    if gen.chance(0.5):
        body[gen.pick(["predefined_options"] * 3 + ["options"])] = gen.field(
            gen.options, 0.25
        )
    if gen.chance(0.3):
        body["predefined_options_defaults"] = gen.field(gen.defaults, 0.25)
    if gen.chance(0.4):
        body[gen.pick(["auto_resubmit_timeout"] * 3 + ["timeout"])] = gen.field(
            gen.timeout, 0.25
        )
    for key in ("feedback_placeholder", "header_label"):
        if gen.chance(0.25):
            body[key] = gen.field(gen.text, 0.25)
    for key in (
        "loop_id",
        "loop_objective",
        "loop_phase",
        "success_criteria",
        "iteration_label",
    ):
        if gen.chance(0.15):
            body[key] = gen.field(gen.text, 0.25)
    if gen.chance(0.06):
        body["prompt_images"] = gen.field(gen.prompt_images, 0.3)
    return with_extras(gen, body)


def create_fuzz(gen: Gen, count: int) -> dict[str, Any]:
    known: list[str] = []
    steps = [
        send(f"create {n}", "/api/tasks", gen, create_body(gen, n, known))
        for n in range(count)
    ]
    return play_module.scenario("fuzz_create", steps, max_tasks=100_000)


def update_body(gen: Gen) -> dict[str, Any]:
    body: dict[str, Any] = {}
    if gen.chance(0.92):
        body[gen.pick(["prompt"] * 8 + ["message"])] = gen.field(gen.words, 0.2)
    if gen.chance(0.5):
        body[gen.pick(["predefined_options"] * 5 + ["options"])] = gen.field(
            gen.options, 0.3
        )
    if gen.chance(0.35):
        body["task_id"] = gen.field(gen.identifier, 0.3)
    if gen.chance(0.4):
        body["auto_resubmit_timeout"] = gen.field(gen.timeout, 0.3)
    return with_extras(gen, body)


def update_fuzz(gen: Gen, count: int) -> dict[str, Any]:
    steps: list[dict[str, Any]] = []
    for n in range(count):
        steps.append(send(f"update {n}", "/api/update", gen, update_body(gen)))
        if gen.chance(0.3):
            steps.append(request(f"read {n}", "/api/feedback", method="GET"))
    return play_module.scenario("fuzz_update", steps, max_tasks=10)


def selected_options_text(gen: Gen) -> str:
    kind = gen.between(0, 9)
    if kind < 6:
        return j(gen.field(gen.options, 0.2))
    if kind < 8:
        text = j(gen.options())
        at = gen.between(0, max(0, len(text) - 1))
        return text[:at] + text[at + 1 :]
    return gen.text()


def pairs_of(gen: Gen, target: str | None) -> list[tuple[str, str]]:
    pairs: list[tuple[str, str]] = []
    if gen.chance(0.85):
        pairs.append(("feedback_text", gen.text()))
    if gen.chance(0.5):
        pairs.append(("selected_options", selected_options_text(gen)))
    if target is not None:
        pairs.append(("task_id", target))
    if gen.chance(0.1):
        pairs.append(("auto_resubmit", str(gen.pick(BOOLS))))
    if gen.chance(0.1):
        pairs.append((gen.word(), gen.text()))
    if gen.chance(0.1) and pairs:
        pairs.append(gen.pick(list(pairs)))
    return pairs


def random_files(gen: Gen) -> list[dict[str, Any]]:
    files = []
    for _ in range(gen.pick([0, 0, 1, 1, 1, 2, 3])):
        kind = gen.between(0, 9)
        if kind < 6:
            data = gen.pick(GOOD_IMAGES)
        elif kind < 8:
            data = gen.pick(pics.corruptions(gen.images_rng, gen.pick(GOOD_IMAGES)))[1]
        else:
            data = gen.pick(pics.ODD_FILES)[1]
        files.append(
            file(
                gen.pick(FIELD_NAMES),
                data,
                filename=gen.pick(GOOD_FILE_NAMES) if gen.chance(0.9) else None,
                content_type=gen.pick(GOOD_MIMES),
            )
        )
    return files


def answer_request(
    gen: Gen, request_id: str, path: str, target: str | None
) -> dict[str, Any]:
    kind = gen.between(0, 9)
    headers = gen.language()
    if kind < 4:
        return form_request(request_id, path, pairs_of(gen, target), headers=headers)
    if kind < 8:
        return multipart_request(
            request_id,
            path,
            fields=pairs_of(gen, target),
            files=random_files(gen),
            headers=headers,
        )
    if kind == 8:
        body = {"feedback_text": gen.text()}
        if target is not None:
            body["task_id"] = target
        return request(
            request_id,
            path,
            body=j(body),
            content_type=gen.media_type(),
            headers=headers,
        )
    return request(request_id, path, body=gen.text().encode("utf-8"), headers=headers)


def submit_body(gen: Gen, target: str | None) -> dict[str, Any]:
    body: dict[str, Any] = {}
    if target is not None:
        body["task_id"] = target
    if gen.chance(0.8):
        body["feedback_text"] = gen.field(gen.text, 0.2)
    if gen.chance(0.2):
        body["user_input"] = gen.field(gen.text, 0.3)
    if gen.chance(0.5):
        body["selected_options"] = gen.field(gen.options, 0.25)
    if gen.chance(0.1):
        body["images"] = gen.value()
    return with_extras(gen, body)


def submit_fuzz(gen: Gen, count: int) -> dict[str, Any]:
    steps: list[dict[str, Any]] = []
    ids: list[str] = []
    for n in range(count):
        fresh = gen.chance(0.6)
        if fresh:
            ids.append(f"s{n}")
            steps.append(
                {
                    "op": "add",
                    "task_id": f"s{n}",
                    "prompt": gen.words(),
                    "options": gen.strings(),
                }
            )
        kind = gen.between(0, 19)
        if kind < 7 and fresh:
            target: str | None = f"s{n}"
        elif kind < 10 and ids:
            target = gen.pick(ids)
        elif kind < 12:
            target = str(gen.pick(["ghost", "  ", "", gen.text()]))
        else:
            target = None
        if gen.chance(0.45):
            steps.append(
                send(f"submit {n}", "/api/submit", gen, submit_body(gen, target))
            )
        else:
            steps.append(answer_request(gen, f"submit {n}", "/api/submit", target))
        if gen.chance(0.3):
            steps.append(request(f"read {n}", "/api/feedback", method="GET"))
    return play_module.scenario("fuzz_submit", steps, max_tasks=100_000)


def extend_request(gen: Gen, request_id: str, task_id: str) -> dict[str, Any]:
    path = f"/api/tasks/{task_id}/extend"
    kind = gen.between(0, 9)
    headers = gen.language()
    if kind == 0:
        return request(request_id, path, headers=headers)
    if kind == 1:
        return request(
            request_id,
            path,
            body=j(gen.value()),
            content_type=JSON_TYPE,
            headers=headers,
        )
    if kind == 2:
        return request(
            request_id,
            path,
            body=j({"seconds": 60, "reason": "typing"}),
            content_type="text/plain",
            headers=headers,
        )
    body: dict[str, Any] = {}
    if gen.chance(0.8):
        body["seconds"] = (
            gen.pick([9, 10, 11, 15, 60, 61, 100, 120, 299, 300, 301, 0, -5])
            if gen.chance(0.8)
            else gen.value()
        )
    if gen.chance(0.6):
        body["reason"] = gen.pick(
            ["manual", "typing", "typing", "manual", "Manual", "", None, 5, "other"]
        )
    return request(
        request_id,
        path,
        body=document(gen, body),
        content_type=JSON_TYPE,
        headers=headers,
    )


def lifecycle_fuzz(gen: Gen, count: int) -> dict[str, Any]:
    ids = [f"t{k}" for k in range(6)]
    steps: list[dict[str, Any]] = [
        {
            "op": "add",
            "task_id": task_id,
            "prompt": f"prompt of {task_id}",
            "timeout": gen.pick([30, 240, 300, 3600]),
            "explicit": gen.chance(0.5),
        }
        for task_id in ids
    ]
    added = 0
    for n in range(count):
        roll = gen.rng.random()
        task_id = str(gen.pick(ids)) if gen.chance(0.92) else "ghost"
        if roll < 0.38:
            steps.append(extend_request(gen, f"extend {n}", task_id))
        elif roll < 0.46:
            steps.append(
                request(
                    f"freeze {n}",
                    f"/api/tasks/{task_id}/freeze",
                    body=j(gen.value()) if gen.chance(0.3) else None,
                    content_type=JSON_TYPE if gen.chance(0.8) else None,
                    headers=gen.language(),
                )
            )
        elif roll < 0.56:
            steps.append(request(f"activate {n}", f"/api/tasks/{task_id}/activate"))
        elif roll < 0.59:
            steps.append(request(f"close {n}", f"/api/tasks/{task_id}/close"))
        elif roll < 0.69:
            steps.append(
                answer_request(gen, f"submit {n}", f"/api/tasks/{task_id}/submit", None)
            )
        elif roll < 0.83:
            added += 1
            new = f"n{added}"
            ids.append(new)
            steps.append(
                {
                    "op": "add",
                    "task_id": new,
                    "prompt": f"prompt of {new}",
                    "timeout": gen.pick([30, 240, 300]),
                    "explicit": gen.chance(0.5),
                }
            )
        else:
            steps.append(
                {
                    "op": "advance",
                    "seconds": gen.pick([1, 5, 29, 30, 61, 120, 300, 1000]),
                }
            )
    return play_module.scenario("fuzz_lifecycle", steps, max_tasks=100_000)


def all_scenarios() -> list[dict[str, Any]]:
    return [
        create_fuzz(Gen(11), 450),
        update_fuzz(Gen(12), 450),
        submit_fuzz(Gen(13), 350),
        lifecycle_fuzz(Gen(14), 600),
    ]


def main() -> None:
    ui = play_module.new_ui()
    data: dict[str, Any] = {
        "python": sys.version.split()[0],
        "scenarios": [
            {"name": item["name"], "input": item, "output": play_module.play(ui, item)}
            for item in all_scenarios()
        ],
    }
    counts = {item["name"]: len(item["output"]) for item in data["scenarios"]}
    print(counts, file=sys.stderr)
    write_vectors("tasks_write_fuzz", data)


if __name__ == "__main__":
    main()
