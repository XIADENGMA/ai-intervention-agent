"""Record what `POST /api/tasks` and its five sub-routes answer, from the real Flask app.

The scenarios are written by hand and walk every branch of the routes: each error text, each
status code, each alias of a key, each way a value can be the wrong type. `tasks_write_feedback.py`
does the same for `/api/submit`, `/api/update` and `/api/feedback`, and `tasks_write_fuzz.py`
plays random bodies. All three use `_tasks_write_play`.

The rate limiter is off, except in the scenario `limits`.

`crates/ai-intervention-agent/tests/tasks_write_routes.rs` plays the same scripts on the Rust
router.
"""

from __future__ import annotations

import base64
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_write_play as play_module
import _uploads_images as pics
from _tasks_write_steps import (
    JSON_TYPE,
    MULTIPART_TYPE,
    file,
    form_request,
    json_request,
    multipart_request,
    repeat,
    request,
)
from _util import write_vectors

PNG = pics.png(16, 8)
JPEG = pics.jpeg(0xE0, seed=1)
GIF = pics.gif()
WEBP = pics.webp()
BMP = pics.bmp()
ANSWER = {
    "user_input": "looks good \u4e2d\u6587 \U0001f600",
    "selected_options": ["alpha"],
}


def add(task_id: str, prompt: str = "", **fields: Any) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, **fields}


def advance(seconds: float) -> dict[str, Any]:
    return {"op": "advance", "seconds": seconds}


def complete(task_id: str, result: dict[str, Any]) -> dict[str, Any]:
    return {"op": "complete", "task_id": task_id, "result": result}


def activate(task_id: str) -> dict[str, Any]:
    return {"op": "activate", "task_id": task_id}


def remove(task_id: str) -> dict[str, Any]:
    return {"op": "remove", "task_id": task_id}


def create(request_id: str, value: Any, **fields: Any) -> dict[str, Any]:
    return json_request(request_id, "/api/tasks", value, **fields)


def b64_text(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii")


def create_fields() -> dict[str, Any]:
    ids = [
        (".", "dot"),
        ("..", "dot dot"),
        (" .. ", "padded dot dot"),
        ("...", "three dots"),
        (".a", "hidden"),
        ("a/b", "slash"),
        ("/", "only slash"),
        ("a\x01b", "control 01"),
        ("a\x1fb", "control 1f"),
        ("a\x7fb", "delete"),
        ("a\x80b", "control 80"),
        ("a\x9fb", "control 9f"),
        ("a\xa0b", "nbsp inside"),
        ("a\u2028b", "line separator inside"),
        ("a b", "space inside"),
        ("\u4efb\u52a1", "cjk"),
        ("\U0001f600", "emoji"),
        ("x" * 512, "512 ascii"),
        ("x" * 513, "513 ascii"),
        ("\u00e9" * 512, "512 accents"),
        ("\u00e9" * 513, "513 accents"),
        ("\U0001f600" * 512, "512 emoji"),
        ("\U0001f600" * 513, "513 emoji"),
        ("\xa0nb\u2003", "padded with nbsp and em space"),
        ("\x1c\x1dfs\x1e\x1f", "padded with separators"),
        ("\t\nid\r\x0b\x0c", "padded with controls"),
    ]
    steps = [
        create("minimal", {"task_id": "a", "prompt": "hello"}),
        create("duplicate", {"task_id": "a", "prompt": "again"}),
        create(
            "legacy keys",
            {"id": "b", "message": "hi", "options": ["x", "y"], "timeout": 30},
        ),
        create(
            "newer keys win",
            {
                "task_id": "c",
                "id": "unused",
                "prompt": "p",
                "message": "m",
                "predefined_options": ["n"],
                "options": ["o"],
                "auto_resubmit_timeout": 20,
                "timeout": 40,
            },
        ),
        create(
            "null options hides the older key",
            {
                "task_id": "d",
                "prompt": "p",
                "predefined_options": None,
                "options": ["o"],
            },
        ),
        create(
            "null id hides the older key", {"task_id": None, "id": "e", "prompt": "p"}
        ),
        create(
            "null prompt hides the older key",
            {"task_id": "e", "prompt": None, "message": "m"},
        ),
        create(
            "null timeout hides the older key",
            {
                "task_id": "e",
                "prompt": "p",
                "auto_resubmit_timeout": None,
                "timeout": 30,
            },
        ),
        create("padded id", {"task_id": "  g  ", "prompt": "p"}),
        create("id with legacy name only", {"id": " h ", "prompt": "p"}),
        create("message with legacy name only", {"task_id": "i", "message": " m "}),
    ]
    for index, value in enumerate(
        ["", "   ", "\t\n", 5, True, False, 1.5, ["a"], {"a": 1}, None]
    ):
        steps.append(create(f"bad id {index}", {"task_id": value, "prompt": "p"}))
    steps.append(create("no id", {"prompt": "p"}))
    for index, value in enumerate(["", 5, True, ["p"], {}, None]):
        steps.append(
            create(f"bad prompt {index}", {"task_id": f"bp{index}", "prompt": value})
        )
    steps += [
        create("no prompt", {"task_id": "np"}),
        create("no id and no prompt", {}),
        create("blank prompt is a prompt", {"task_id": "blank", "prompt": " \n "}),
        create("id before prompt", {"task_id": "", "prompt": ""}),
    ]
    for index, (value, label) in enumerate(ids):
        steps.append(create(f"id {label}", {"task_id": value, "prompt": f"p{index}"}))
    placeholders: list[Any] = [
        "type here",
        "  padded  ",
        "p" * 200,
        "p" * 201,
        "p" * 250,
        " " * 5 + "p" * 200 + " " * 5,
        " " * 5 + "p" * 201 + " " * 5,
        "\u4e2d" * 201,
        "\U0001f600" * 201,
        " " * 300,
        "",
        5,
        None,
        ["x"],
        True,
    ]
    for index, value in enumerate(placeholders):
        steps.append(
            create(
                f"placeholder {index}",
                {"task_id": f"ph{index}", "prompt": "p", "feedback_placeholder": value},
            )
        )
    labels: list[Any] = [
        "Label",
        "  padded  ",
        "x" * 16,
        "x" * 17,
        "\u4e2d" * 17,
        "\U0001f600" * 17,
        "   ",
        "",
        5,
        None,
    ]
    for index, value in enumerate(labels):
        steps.append(
            create(
                f"header {index}",
                {"task_id": f"hl{index}", "prompt": "p", "header_label": value},
            )
        )
    loop_keys = [
        "loop_id",
        "loop_objective",
        "loop_phase",
        "success_criteria",
        "iteration_label",
    ]
    steps.append(
        create(
            "loop fields",
            {
                "task_id": "loop1",
                "prompt": "p",
                "loop_id": "L1",
                "loop_objective": "Ship it",
                "loop_phase": "implement",
                "success_criteria": "tests pass",
                "iteration_label": "iter-1",
            },
        )
    )
    steps.append(
        create(
            "loop carries text", {"task_id": "loop2", "prompt": "p", "loop_id": "L1"}
        )
    )
    steps.append(
        create(
            "loop does not carry a phase",
            {"task_id": "loop3", "prompt": "p", "loop_id": "L1", "loop_phase": "  "},
        )
    )
    steps.append(
        create(
            "loop with a blank objective",
            {
                "task_id": "loop4",
                "prompt": "p",
                "loop_id": "L1",
                "loop_objective": "  ",
            },
        )
    )
    for key, limit in zip(loop_keys, [64, 500, 32, 500, 32], strict=True):
        for size in (limit, limit + 1):
            steps.append(
                create(
                    f"{key} of {size}",
                    {"task_id": f"{key}-{size}", "prompt": "p", key: "z" * size},
                )
            )
        for index, value in enumerate([5, None, ["a"], True, "", "  "]):
            steps.append(
                create(
                    f"{key} value {index}",
                    {"task_id": f"{key}-v{index}", "prompt": "p", key: value},
                )
            )
    return play_module.scenario("create_fields", steps, max_tasks=1000)


def create_options() -> dict[str, Any]:
    defaults_cases: list[Any] = [
        [True, False, True],
        [1, 0, 2.5, 0.0, -1],
        [
            "true",
            "TRUE",
            "True",
            "1",
            "yes",
            "YES",
            "y",
            "Y",
            "on",
            "ON",
            "selected",
            "SELECTED",
        ],
        [
            "false",
            "no",
            "n",
            "off",
            "0",
            "",
            "  ",
            " true ",
            "\ttrue\n",
            "selected ",
            "checked",
            "t",
        ],
        [None, [], {}, [True], {"a": 1}],
        [True],
        [],
        [True, True, True, True, True, True],
        ["\u00a0yes", "yes\u2003"],
    ]
    steps = [
        create(
            "options and defaults",
            {
                "task_id": "o1",
                "prompt": "p",
                "predefined_options": ["a", "b", "c"],
                "predefined_options_defaults": [True, False, True],
            },
        ),
        create(
            "blank options leave with their defaults",
            {
                "task_id": "o2",
                "prompt": "p",
                "predefined_options": ["a", "  ", "b", "", "c"],
                "predefined_options_defaults": [True, True, False, True, True],
            },
        ),
        create(
            "blank options without defaults",
            {"task_id": "o3", "prompt": "p", "predefined_options": ["a", "  ", "b"]},
        ),
        create(
            "padded options",
            {
                "task_id": "o4",
                "prompt": "p",
                "predefined_options": ["  a  ", "\tb\n", "\u3000c\u3000"],
            },
        ),
        create(
            "empty options", {"task_id": "o5", "prompt": "p", "predefined_options": []}
        ),
        create(
            "empty options with defaults",
            {
                "task_id": "o6",
                "prompt": "p",
                "predefined_options": [],
                "predefined_options_defaults": [True],
            },
        ),
        create(
            "defaults without options",
            {
                "task_id": "o7",
                "prompt": "p",
                "predefined_options_defaults": [True, "yes", 0],
            },
        ),
        create(
            "null defaults",
            {
                "task_id": "o8",
                "prompt": "p",
                "predefined_options": ["a"],
                "predefined_options_defaults": None,
            },
        ),
        create(
            "repeated options stay",
            {
                "task_id": "o9",
                "prompt": "p",
                "predefined_options": ["a", "a", "a"],
                "predefined_options_defaults": [True, False, True],
            },
        ),
    ]
    for size in (9_999, 10_000, 10_001, 12_000):
        steps.append(
            create(
                f"option of {size}",
                {
                    "task_id": f"long{size}",
                    "prompt": "p",
                    "predefined_options": ["x" * size, "short"],
                    "predefined_options_defaults": [True, True],
                },
            )
        )
    steps.append(
        create(
            "option of emoji",
            {
                "task_id": "longemoji",
                "prompt": "p",
                "predefined_options": ["\U0001f600" * 10_001],
            },
        )
    )
    for index, value in enumerate(defaults_cases):
        steps.append(
            create(
                f"defaults {index}",
                {
                    "task_id": f"d{index}",
                    "prompt": "p",
                    "predefined_options": [
                        "a",
                        "b",
                        "c",
                        "d",
                        "e",
                        "f",
                        "g",
                        "h",
                        "i",
                        "j",
                        "k",
                        "l",
                    ],
                    "predefined_options_defaults": value,
                },
            )
        )
        steps.append(
            create(
                f"defaults without options {index}",
                {
                    "task_id": f"dn{index}",
                    "prompt": "p",
                    "predefined_options_defaults": value,
                },
            )
        )
    for index, value in enumerate(["abc", 5, True, {}, {"a": ["b"]}, 1.5]):
        steps.append(
            create(
                f"options not a list {index}",
                {"task_id": f"nl{index}", "prompt": "p", "predefined_options": value},
            )
        )
        steps.append(
            create(
                f"legacy options not a list {index}",
                {"task_id": f"nll{index}", "prompt": "p", "options": value},
            )
        )
        steps.append(
            create(
                f"defaults not a list {index}",
                {
                    "task_id": f"dl{index}",
                    "prompt": "p",
                    "predefined_options": ["a"],
                    "predefined_options_defaults": value,
                },
            )
        )
    for index, value in enumerate(
        [["a", 5], [None], [["x"]], [{"label": "x"}], [True], ["a", None], [1.5], [{}]]
    ):
        steps.append(
            create(
                f"option elements {index}",
                {"task_id": f"oe{index}", "prompt": "p", "predefined_options": value},
            )
        )
    steps.append(
        create(
            "options are checked before defaults",
            {
                "task_id": "order",
                "prompt": "p",
                "predefined_options": [5],
                "predefined_options_defaults": "x",
            },
        )
    )
    steps.append(
        create(
            "id and prompt are checked before options",
            {"task_id": "", "prompt": "", "predefined_options": 5},
        )
    )
    steps.append(
        create(
            "usable id is checked before options",
            {"task_id": "a/b", "prompt": "p", "predefined_options": 5},
        )
    )
    return play_module.scenario("create_options", steps, max_tasks=1000)


def create_timeouts() -> dict[str, Any]:
    raw_values: list[str] = [
        "0",
        "-1",
        "-100",
        "1",
        "9",
        "10",
        "11",
        "240",
        "3600",
        "3601",
        "100000",
        "9223372036854775807",
        "-9223372036854775808",
        "1.5",
        "10.9",
        "9.99",
        "-0.5",
        "0.0",
        "1e3",
        "1E2",
        "2.5e2",
        "1e30",
        "-1e30",
        '"30"',
        '" 30 "',
        '"+30"',
        '"-5"',
        '"0"',
        '"1_0"',
        '"1__0"',
        '"_10"',
        '"10_"',
        '"\u0663\u0660"',
        '"\uff13\uff10"',
        '"\u06f3\u06f0"',
        '"0x10"',
        '"1e3"',
        '"abc"',
        '""',
        '"   "',
        '"3.5"',
        '"30\u00a0"',
        '"\u200930"',
        '"\\n30\\n"',
        '"٣٠"',
        "true",
        "false",
        "null",
        "[]",
        "{}",
        "[30]",
        '{"a":30}',
    ]
    steps = []
    for index, raw in enumerate(raw_values):
        for key in ("auto_resubmit_timeout", "timeout"):
            body = f'{{"task_id":"t{index}{key[0]}","prompt":"p","{key}":{raw}}}'
            steps.append(
                request(
                    f"{key} {raw}",
                    "/api/tasks",
                    body=body,
                    content_type=JSON_TYPE,
                )
            )
    steps += [
        create("no timeout", {"task_id": "none", "prompt": "p"}),
        create(
            "both keys",
            {
                "task_id": "both",
                "prompt": "p",
                "auto_resubmit_timeout": 100,
                "timeout": 200,
            },
        ),
        create(
            "bad newer key and good older key",
            {
                "task_id": "bn",
                "prompt": "p",
                "auto_resubmit_timeout": "x",
                "timeout": 20,
            },
        ),
        create(
            "good newer key and bad older key",
            {
                "task_id": "gn",
                "prompt": "p",
                "auto_resubmit_timeout": 20,
                "timeout": "x",
            },
        ),
    ]
    return play_module.scenario("create_timeouts", steps, max_tasks=1000)


def countdown(seconds: int) -> dict[str, Any]:
    steps = [
        create("default", {"task_id": "d", "prompt": "p"}),
        create("explicit", {"task_id": "e", "prompt": "p", "timeout": 50}),
        create("explicit zero", {"task_id": "z", "prompt": "p", "timeout": 0}),
    ]
    return play_module.scenario(
        f"create_countdown_{seconds}".replace("-", "minus"),
        steps,
        frontend_countdown=seconds,
    )


def prompt_images() -> dict[str, Any]:
    def image(data: bytes, **extra: Any) -> dict[str, Any]:
        return {"data": b64_text(data), **extra}

    cases: list[tuple[str, Any]] = [
        ("one png", [image(PNG)]),
        (
            "five formats",
            [image(PNG), image(JPEG), image(GIF), image(WEBP), image(BMP)],
        ),
        ("mime is ignored", [image(PNG, mime="image/jpeg", mime_type="text/plain")]),
        ("not base64", [{"data": "!!!!"}]),
        (
            "base64 with a newline",
            [{"data": b64_text(PNG)[:8] + "\n" + b64_text(PNG)[8:]}],
        ),
        ("not an image", [image(b"just text")]),
        ("empty data", [{"data": ""}]),
        ("no data", [{"mime": "image/png"}]),
        ("data is a number", [{"data": 5}]),
        ("entries that are not objects", ["x", 5, None, True, [image(PNG)]]),
        ("a bad entry keeps its place", [image(b"text"), image(PNG), "x", image(JPEG)]),
        ("nine entries", [image(PNG)] * 9),
        ("eight entries", [image(PNG)] * 8),
        ("not a list", image(PNG)),
        ("a string", b64_text(PNG)),
        ("null", None),
        ("an empty list", []),
    ]
    steps = []
    for index, (label, value) in enumerate(cases):
        steps.append(
            create(
                f"images {label}",
                {
                    "task_id": f"i{index}",
                    "prompt": "see the pictures",
                    "prompt_images": value,
                },
            )
        )

    def big(count: int, groups: int) -> list[Any]:
        """`count` pictures, each a PNG header and `groups` * 3 bytes of zeros, as raw JSON."""
        entry = ['{"data":"' + b64_text(PNG[:48]), repeat("A", 4 * groups), '"}']
        body: list[Any] = ['{"task_id":"BIG","prompt":"p","prompt_images":[']
        for position in range(count):
            body += ([","] if position else []) + entry
        return [*body, "]}"]

    for label, count, groups in [
        ("a picture over its size", 1, 3_000_000),
        ("a picture at its size", 1, 2_796_186),
        ("a picture a byte over its size", 1, 2_796_187),
        ("three pictures over the total", 3, 2_300_000),
        ("two pictures at the total", 2, 2_796_186),
    ]:
        body = big(count, groups)
        body[0] = body[0].replace("BIG", f"big{count}-{groups}")
        steps.append(
            request(
                f"images {label}",
                "/api/tasks",
                body=body,
                content_type=JSON_TYPE,
            )
        )
    return play_module.scenario("prompt_images", steps, max_tasks=1000)


def create_bodies() -> dict[str, Any]:
    good = '{"task_id":"x","prompt":"p"}'
    path = "/api/tasks"
    steps = [
        request("no body", path),
        request("no content type", path, body=good),
        request("text plain", path, body=good, content_type="text/plain"),
        request(
            "form type",
            path,
            body=good,
            content_type="application/x-www-form-urlencoded",
        ),
        request("json type and no body", path, content_type=JSON_TYPE),
        request("json type and empty text", path, body="", content_type=JSON_TYPE),
        request(
            "charset",
            "/api/tasks",
            body='{"task_id":"c1","prompt":"p"}',
            content_type="application/json; charset=utf-8",
        ),
        request(
            "odd charset",
            "/api/tasks",
            body='{"task_id":"c2","prompt":"p"}',
            content_type="application/json; charset=latin-1",
        ),
        request(
            "upper case type",
            "/api/tasks",
            body='{"task_id":"c3","prompt":"p"}',
            content_type="Application/JSON",
        ),
        request(
            "vendor json type",
            "/api/tasks",
            body='{"task_id":"c4","prompt":"p"}',
            content_type="application/vnd.api+json",
        ),
        request(
            "plus json type",
            "/api/tasks",
            body='{"task_id":"c5","prompt":"p"}',
            content_type="application/x-thing+json",
        ),
        request(
            "text json type",
            "/api/tasks",
            body='{"task_id":"c6","prompt":"p"}',
            content_type="text/json",
        ),
        request(
            "type with space",
            "/api/tasks",
            body='{"task_id":"c7","prompt":"p"}',
            content_type=" application/json ",
        ),
        request(
            "type with parameter",
            "/api/tasks",
            body='{"task_id":"c8","prompt":"p"}',
            content_type="application/json;x=y",
        ),
        request(
            "type is json only as a prefix",
            "/api/tasks",
            body='{"task_id":"c9","prompt":"p"}',
            content_type="application/jsonx",
        ),
        request(
            "type is application plus",
            "/api/tasks",
            body='{"task_id":"c10","prompt":"p"}',
            content_type="application/+json",
        ),
        request(
            "type is a bare json",
            "/api/tasks",
            body='{"task_id":"c11","prompt":"p"}',
            content_type="json",
        ),
        request(
            "utf-8 bom",
            "/api/tasks",
            body=b"\xef\xbb\xbf" + b'{"task_id":"b1","prompt":"p"}',
            content_type=JSON_TYPE,
        ),
        request(
            "utf-16 le",
            "/api/tasks",
            body='{"task_id":"u16","prompt":"p"}'.encode("utf-16"),
            content_type=JSON_TYPE,
        ),
        request(
            "utf-16 be",
            "/api/tasks",
            body='{"task_id":"u16b","prompt":"p"}'.encode("utf-16-be"),
            content_type=JSON_TYPE,
        ),
        request(
            "utf-32",
            "/api/tasks",
            body='{"task_id":"u32","prompt":"p"}'.encode("utf-32"),
            content_type=JSON_TYPE,
        ),
        request(
            "latin-1 bytes",
            "/api/tasks",
            body=b'{"task_id":"l1","prompt":"caf\xe9"}',
            content_type=JSON_TYPE,
        ),
        request(
            "not utf-8",
            "/api/tasks",
            body=b'{"task_id":"ff","prompt":"\xff\xfe"}',
            content_type=JSON_TYPE,
        ),
        request(
            "a lone surrogate",
            "/api/tasks",
            body='{"task_id":"sur","prompt":"a\\ud800b"}',
            content_type=JSON_TYPE,
        ),
        request(
            "a surrogate pair",
            "/api/tasks",
            body='{"task_id":"pair","prompt":"\\ud83d\\ude00"}',
            content_type=JSON_TYPE,
        ),
        request(
            "a low surrogate first",
            "/api/tasks",
            body='{"task_id":"low","prompt":"\\ude00\\ud83d"}',
            content_type=JSON_TYPE,
        ),
        request(
            "an escaped slash and quote",
            "/api/tasks",
            body='{"task_id":"esc","prompt":"a\\/b\\"c\\u0000d"}',
            content_type=JSON_TYPE,
        ),
        request(
            "a raw control character",
            "/api/tasks",
            body='{"task_id":"ctl","prompt":"a\x01b"}',
            content_type=JSON_TYPE,
        ),
        request(
            "a raw tab",
            "/api/tasks",
            body='{"task_id":"tab","prompt":"a\tb"}',
            content_type=JSON_TYPE,
        ),
        request(
            "a raw newline",
            "/api/tasks",
            body='{"task_id":"nl","prompt":"a\nb"}',
            content_type=JSON_TYPE,
        ),
        request(
            "a null byte in the id",
            "/api/tasks",
            body='{"task_id":"a\\u0000b","prompt":"p"}',
            content_type=JSON_TYPE,
        ),
        request(
            "white space around",
            "/api/tasks",
            body='  \n\t {"task_id":"ws","prompt":"p"} \r\n ',
            content_type=JSON_TYPE,
        ),
        request(
            "form feed around",
            "/api/tasks",
            body='\x0c{"task_id":"ff2","prompt":"p"}',
            content_type=JSON_TYPE,
        ),
        request(
            "non breaking space around",
            "/api/tasks",
            body='\xa0{"task_id":"nb","prompt":"p"}',
            content_type=JSON_TYPE,
        ),
        request(
            "duplicate keys",
            "/api/tasks",
            body='{"task_id":"first","task_id":"second","prompt":"p","prompt":"q"}',
            content_type=JSON_TYPE,
        ),
        request(
            "big exponent",
            "/api/tasks",
            body='{"task_id":"exp","prompt":"p","timeout":1E2}',
            content_type=JSON_TYPE,
        ),
        request(
            "negative zero",
            "/api/tasks",
            body='{"task_id":"nz","prompt":"p","timeout":-0}',
            content_type=JSON_TYPE,
        ),
        request(
            "negative zero float",
            "/api/tasks",
            body='{"task_id":"nzf","prompt":"p","timeout":-0.0}',
            content_type=JSON_TYPE,
        ),
        request(
            "a leading zero",
            "/api/tasks",
            body='{"task_id":"lz","prompt":"p","timeout":012}',
            content_type=JSON_TYPE,
        ),
        request(
            "a plus sign",
            "/api/tasks",
            body='{"task_id":"plus","prompt":"p","timeout":+5}',
            content_type=JSON_TYPE,
        ),
        request(
            "a bare dot",
            "/api/tasks",
            body='{"task_id":"dot","prompt":"p","timeout":.5}',
            content_type=JSON_TYPE,
        ),
        request(
            "a trailing dot",
            "/api/tasks",
            body='{"task_id":"td","prompt":"p","timeout":5.}',
            content_type=JSON_TYPE,
        ),
    ]
    for index, text in enumerate(
        [
            "{",
            "}",
            "{}",
            "[]",
            "[1,2]",
            "5",
            "-5",
            "1.5",
            '"text"',
            "null",
            "true",
            "false",
            "{,}",
            '{"a":}',
            '{"a":1,}',
            '{"a":1}}',
            '{"a":1} x',
            '{"a":1}{"b":2}',
            "{'task_id':'q','prompt':'p'}",
            '{task_id:"q"}',
            '{"task_id":"q","prompt":"p"} // c',
            '/* c */ {"task_id":"q","prompt":"p"}',
            '{"task_id":"q","prompt":"p",}',
            '{"task_id":"q" "prompt":"p"}',
            '{"task_id" "q"}',
            '{"task_id":"q","prompt":"unterminated}',
            '{"task_id":"q","prompt":"bad \\x escape"}',
            '{"task_id":"q","prompt":"bad \\u12 escape"}',
            "\x00",
            '{"task_id":"q","prompt":"p"}\x00',
            "nul",
            "undefined",
            "True",
            "None",
            "0",
            "0.0",
            "-",
            "[",
            "]",
            "\u201c",
            "{\u201ctask_id\u201d:\u201cq\u201d}",
        ]
    ):
        steps.append(
            request(
                f"text {index} {text[:18]!r}", path, body=text, content_type=JSON_TYPE
            )
        )
    nesting = 100_000
    steps += [
        request(
            "nested objects",
            path,
            body=[
                '{"task_id":"nest","prompt":"p","x":',
                repeat("[", 300),
                repeat("]", 300),
                "}",
            ],
            content_type=JSON_TYPE,
        ),
        request(
            "nested to the limit",
            path,
            body=[
                '{"task_id":"nest64","prompt":"p","x":',
                repeat("[", 60),
                repeat("]", 60),
                "}",
            ],
            content_type=JSON_TYPE,
        ),
        request(
            "nested far too deep",
            path,
            body=[
                '{"task_id":"nestbig","prompt":"p","x":',
                repeat("[", nesting),
                repeat("]", nesting),
                "}",
            ],
            content_type=JSON_TYPE,
        ),
        request(
            "a big prompt",
            path,
            body=['{"task_id":"big","prompt":"', repeat("x", 6 * 1024 * 1024), '"}'],
            content_type=JSON_TYPE,
            watch=["big"],
        ),
        request(
            "a prompt at the hard limit",
            path,
            body=['{"task_id":"hard","prompt":"', repeat("x", 10 * 1024 * 1024), '"}'],
            content_type=JSON_TYPE,
            watch=["hard"],
        ),
        request(
            "a prompt over the hard limit",
            path,
            body=[
                '{"task_id":"over","prompt":"',
                repeat("x", 10 * 1024 * 1024 + 1),
                '"}',
            ],
            content_type=JSON_TYPE,
            watch=["over"],
        ),
        request(
            "a prompt of wide characters over the limit",
            path,
            body=[
                '{"task_id":"wide","prompt":"',
                repeat("\u00e9", 5 * 1024 * 1024 + 1),
                '"}',
            ],
            content_type=JSON_TYPE,
            watch=["wide"],
        ),
        request(
            "a body over the limit",
            path,
            body='{"task_id":"x","prompt":"p"}',
            content_type=JSON_TYPE,
            length=105_906_177,
        ),
        request(
            "a form body over the limit",
            path,
            body="a=b",
            content_type="application/x-www-form-urlencoded",
            length=105_906_177,
        ),
        request(
            "a body with no type over the limit", path, body="a", length=105_906_177
        ),
        request(
            "a body over the limit and bad json",
            path,
            body="{",
            content_type=JSON_TYPE,
            length=105_906_177,
        ),
    ]
    return play_module.scenario("create_bodies", steps, max_tasks=1000)


def create_limits() -> dict[str, Any]:
    steps = [
        create("first", {"task_id": "a", "prompt": "p"}),
        create("second", {"task_id": "b", "prompt": "p"}),
        create("third", {"task_id": "c", "prompt": "p"}),
        create("queue full", {"task_id": "d", "prompt": "p"}),
        create("duplicate while full", {"task_id": "a", "prompt": "p"}),
        {"op": "complete", "task_id": "a", "result": ANSWER},
        create("a place after an answer", {"task_id": "d", "prompt": "p"}),
        create("the answered id stays taken", {"task_id": "a", "prompt": "p"}),
        {"op": "remove", "task_id": "a"},
        create("the id after a removal", {"task_id": "a", "prompt": "p"}),
        create("queue full again", {"task_id": "e", "prompt": "p"}),
    ]
    return play_module.scenario("create_limits", steps, max_tasks=3)


def extend_cases() -> dict[str, Any]:
    def extend(
        request_id: str, task_id: str, value: Any = None, **fields: Any
    ) -> dict[str, Any]:
        path = f"/api/tasks/{task_id}/extend"
        if value is None:
            return request(request_id, path, **fields)
        return json_request(request_id, path, value, **fields)

    steps: list[dict[str, Any]] = [
        add("t", "p", timeout=100, explicit=True),
        add("frozen", "p", timeout=0),
        add("done", "p", timeout=60),
        complete("done", ANSWER),
        add("last", "p", timeout=3590),
        extend("no body", "t"),
        extend("empty object", "t", {}),
        extend("seconds 30", "t", {"seconds": 30}),
        extend("seconds 10", "t", {"seconds": 10}),
        extend("seconds 300", "t", {"seconds": 300}),
        extend("limit reached", "t", {"seconds": 60}),
        extend("limit reached with a bad range", "t", {"seconds": 5}),
        extend("unknown task", "nope", {"seconds": 60}),
        extend("unknown task and bad seconds", "nope", {"seconds": "x"}),
        extend("unknown task and bad reason", "nope", {"reason": "x"}),
        extend("frozen task", "frozen", {"seconds": 60}),
        extend("completed task", "done", {"seconds": 60}),
        extend("completed task and bad range", "done", {"seconds": 1}),
        extend("frozen task and bad range", "frozen", {"seconds": 1}),
        extend("top of the range", "last", {"seconds": 300}),
    ]
    for index, raw in enumerate(
        [
            "30.0",
            "30.5",
            "1e2",
            '"30"',
            "true",
            "false",
            "null",
            "[]",
            "[30]",
            "{}",
            '""',
            '"abc"',
            "-0",
            "0",
            "9",
            "10",
            "11",
            "299",
            "300",
            "301",
            "-60",
            "100000",
            "9223372036854775807",
            "-9223372036854775808",
        ]
    ):
        steps.append(add(f"s{index}", "p", timeout=100))
        steps.append(
            request(
                f"seconds {raw}",
                f"/api/tasks/s{index}/extend",
                body=f'{{"seconds":{raw}}}',
                content_type=JSON_TYPE,
            )
        )
    for index, raw in enumerate(
        [
            '"manual"',
            '"typing"',
            '"Manual"',
            '"TYPING"',
            '" typing"',
            '"other"',
            '""',
            "null",
            "true",
            "5",
            "[]",
            '["typing"]',
            "{}",
        ]
    ):
        steps.append(add(f"r{index}", "p", timeout=100))
        steps.append(
            request(
                f"reason {raw}",
                f"/api/tasks/r{index}/extend",
                body=f'{{"seconds":60,"reason":{raw}}}',
                content_type=JSON_TYPE,
            )
        )
    steps += [
        add("typing", "p", timeout=100),
        *[
            extend(f"typing {n}", "typing", {"seconds": 10, "reason": "typing"})
            for n in range(32)
        ],
        extend("manual after typing", "typing", {"seconds": 10}),
        add("mixed", "p", timeout=100),
        extend("mixed manual 1", "mixed", {"seconds": 10}),
        extend("mixed typing 1", "mixed", {"seconds": 10, "reason": "typing"}),
        extend("mixed manual 2", "mixed", {"seconds": 10, "reason": "manual"}),
        extend("mixed manual 3", "mixed", {"seconds": 10}),
        extend("mixed manual 4", "mixed", {"seconds": 10}),
        extend("mixed typing 2", "mixed", {"seconds": 10, "reason": "typing"}),
        advance(30),
        extend("after time passed", "t", {"seconds": 10}),
        add("fresh", "p", timeout=100),
        advance(30.5),
        extend("remaining time moves", "fresh", {"seconds": 60}),
        advance(500),
        extend("after the deadline", "fresh", {"seconds": 60}),
    ]
    for index, (label, text, content_type) in enumerate(
        [
            ("not json", "{", JSON_TYPE),
            ("an array", "[1]", JSON_TYPE),
            ("a number", "5", JSON_TYPE),
            ("a string", '"x"', JSON_TYPE),
            ("null", "null", JSON_TYPE),
            ("text plain", '{"seconds":30}', "text/plain"),
            ("form", "seconds=30", "application/x-www-form-urlencoded"),
            ("empty json", "", JSON_TYPE),
            ("json with a bom", "\ufeff" + '{"seconds":30}', JSON_TYPE),
            ("charset", '{"seconds":30}', "application/json; charset=utf-8"),
            ("vendor", '{"seconds":30}', "application/vnd.x+json"),
            ("garbage after", '{"seconds":30} x', JSON_TYPE),
        ]
    ):
        steps.append(add(f"b{index}", "p", timeout=100))
        steps.append(
            request(
                f"body {label}",
                f"/api/tasks/b{index}/extend",
                body=text,
                content_type=content_type,
            )
        )
    steps.append(
        request(
            "a body over the limit",
            "/api/tasks/t/extend",
            body="{}",
            content_type=JSON_TYPE,
            length=105_906_177,
        )
    )
    steps.append(
        request(
            "a body over the limit for a missing task",
            "/api/tasks/nope/extend",
            body="{}",
            content_type=JSON_TYPE,
            length=105_906_177,
        )
    )
    steps += [
        request("get", "/api/tasks/t/extend", method="GET"),
        request("put", "/api/tasks/t/extend", method="PUT"),
        request("delete", "/api/tasks/t/extend", method="DELETE"),
        request("head", "/api/tasks/t/extend", method="HEAD"),
        request("trailing slash", "/api/tasks/t/extend/"),
        request("empty id", "/api/tasks//extend"),
        request("encoded slash id", "/api/tasks/a%2Fb/extend"),
        request("encoded id", "/api/tasks/%E4%BB%BB/extend"),
        request("upper case", "/api/tasks/t/Extend"),
    ]
    return play_module.scenario("extend", steps, max_tasks=1000)


def freeze_cases() -> dict[str, Any]:
    def freeze(request_id: str, task_id: str, **fields: Any) -> dict[str, Any]:
        return request(request_id, f"/api/tasks/{task_id}/freeze", **fields)

    steps: list[dict[str, Any]] = [
        add("t", "p", timeout=100),
        add("zero", "p", timeout=0),
        add("done", "p", timeout=60),
        complete("done", ANSWER),
        add("explicit", "p", timeout=50, explicit=True),
        freeze("freeze", "t"),
        freeze("freeze again", "t"),
        freeze("already frozen from the start", "zero"),
        freeze("completed", "done"),
        freeze("unknown", "nope"),
        freeze("explicit", "explicit"),
        freeze("with a json body", "nope", body='{"a":1}', content_type=JSON_TYPE),
        freeze("with a bad json body", "nope", body="{", content_type=JSON_TYPE),
        freeze("with a body over the limit", "nope", body="x", length=105_906_177),
        request(
            "extend after freeze",
            "/api/tasks/t/extend",
            body='{"seconds":60}',
            content_type=JSON_TYPE,
        ),
        request("get", "/api/tasks/t/freeze", method="GET"),
        request("delete", "/api/tasks/t/freeze", method="DELETE"),
        request("head", "/api/tasks/t/freeze", method="HEAD"),
        request("trailing slash", "/api/tasks/t/freeze/"),
        request("empty id", "/api/tasks//freeze"),
        request("encoded id", "/api/tasks/%E4%BB%BB/freeze"),
        add("later", "p", timeout=100),
        advance(10),
        freeze("freeze later", "later"),
    ]
    return play_module.scenario("freeze", steps, max_tasks=1000)


def activate_cases() -> dict[str, Any]:
    def act(request_id: str, task_id: str, **fields: Any) -> dict[str, Any]:
        return request(request_id, f"/api/tasks/{task_id}/activate", **fields)

    steps: list[dict[str, Any]] = [
        add("a", "p"),
        add("b", "p"),
        add("c", "p"),
        add("done", "p"),
        complete("done", ANSWER),
        act("activate b", "b"),
        act("activate b again", "b"),
        act("activate c", "c"),
        act("activate a", "a"),
        act("completed task", "done"),
        act("unknown task", "nope"),
        act("unicode id", "%E4%BB%BB%E5%8A%A1"),
        act("with a json body", "a", body='{"x":1}', content_type=JSON_TYPE),
        act("with a body over the limit", "b", body="x", length=105_906_177),
        remove("a"),
        act("removed task", "a"),
        request("get", "/api/tasks/b/activate", method="GET"),
        request("put", "/api/tasks/b/activate", method="PUT"),
        request("head", "/api/tasks/b/activate", method="HEAD"),
        request("trailing slash", "/api/tasks/b/activate/"),
        request("empty id", "/api/tasks//activate"),
        request("dot id", "/api/tasks/./activate"),
        request("dot dot id", "/api/tasks/../activate"),
    ]
    return play_module.scenario("activate", steps, max_tasks=1000)


def close_cases() -> dict[str, Any]:
    def close(request_id: str, task_id: str, **fields: Any) -> dict[str, Any]:
        return request(request_id, f"/api/tasks/{task_id}/close", **fields)

    steps: list[dict[str, Any]] = [
        add("a", "p"),
        add("b", "p"),
        add("c", "p"),
        add("done", "p"),
        complete("done", ANSWER),
        close("close the active task", "a"),
        close("close it again", "a"),
        close("close a pending task", "c"),
        close("close a completed task", "done"),
        close("close it again", "done"),
        close("unknown task", "nope"),
        close("with a json body", "b", body='{"x":1}', content_type=JSON_TYPE),
        close("the last task", "b"),
        close("an empty queue", "b"),
        request("get", "/api/tasks/b/close", method="GET"),
        request("delete", "/api/tasks/b/close", method="DELETE"),
        request("head", "/api/tasks/b/close", method="HEAD"),
        request("trailing slash", "/api/tasks/b/close/"),
        request("empty id", "/api/tasks//close"),
        add("late", "p"),
        close("with a body over the limit", "late", body="x", length=105_906_177),
        close(
            "with a body over the limit for a missing task",
            "gone",
            body="x",
            length=105_906_177,
        ),
    ]
    return play_module.scenario("close", steps, max_tasks=1000)


def submit_cases() -> dict[str, Any]:
    def submit(
        request_id: str, task_id: str, pairs: list[tuple[str, str]], **fields: Any
    ) -> dict[str, Any]:
        return form_request(request_id, f"/api/tasks/{task_id}/submit", pairs, **fields)

    def upload(request_id: str, task_id: str, **fields: Any) -> dict[str, Any]:
        return multipart_request(request_id, f"/api/tasks/{task_id}/submit", **fields)

    options_cases: list[tuple[str, str]] = [
        ("array", '["a","b"]'),
        ("padded elements", '[" a ","\\tb\\n","\\u3000c\\u3000"]'),
        ("blank elements", '["a","","  ","b"]'),
        ("repeats", '["a","a"]'),
        ("empty array", "[]"),
        ("number element", '["a",5]'),
        ("null element", '["a",null]'),
        ("list element", '[["a"]]'),
        ("object element", '[{"a":1}]'),
        ("object", '{"a":1}'),
        ("string", '"a"'),
        ("number", "5"),
        ("null", "null"),
        ("true", "true"),
        ("not json", "[a,b]"),
        ("broken", '["a"'),
        ("empty text", ""),
        ("spaces", "   "),
        ("trailing text", '["a"] x'),
        ("single quotes", "['a']"),
        ("deep nesting", "[" * 400 + "]" * 400),
        ("nesting at the limit", "[" * 60 + "]" * 60),
        ("huge integer", "[" + "9" * 5000 + "]"),
        ("lone surrogate", '["a\\ud800"]'),
        ("whitespace around", ' \n["a"]\t'),
        ("bom", "\ufeff" + '["a"]'),
    ]
    steps: list[dict[str, Any]] = [
        add("t1", "p"),
        add("t2", "p"),
        add("t3", "p"),
        submit("text only", "t1", [("feedback_text", "hello \r\nworld\rend\n")]),
        submit("answered twice", "t1", [("feedback_text", "again")]),
        submit("unknown task", "nope", [("feedback_text", "x")]),
        submit("empty text is an answer", "t2", [("feedback_text", "")]),
        submit("options only", "t3", [("selected_options", '["a"]')]),
    ]
    for index, (label, value) in enumerate(options_cases):
        steps.append(add(f"o{index}", "p"))
        steps.append(
            submit(
                f"options {label}",
                f"o{index}",
                [("feedback_text", "x"), ("selected_options", value)],
            )
        )
    for index, (label, pairs) in enumerate(
        [
            ("no fields", []),
            ("unknown field", [("foo", "bar")]),
            ("only task id", [("task_id", "x")]),
            ("only auto resubmit", [("auto_resubmit", "1")]),
            ("two texts", [("feedback_text", "first"), ("feedback_text", "second")]),
            ("padded text keeps its space", [("feedback_text", "  padded  ")]),
            ("text with line breaks", [("feedback_text", "a\r\nb\rc\nd\r\n\r\ne")]),
            ("wide text", [("feedback_text", "\u4e2d\u6587 \U0001f600")]),
            ("lone cr", [("feedback_text", "\r")]),
            (
                "two options fields",
                [("selected_options", '["a"]'), ("selected_options", '["b"]')],
            ),
            ("options and unknown", [("selected_options", "[]"), ("zzz", "1")]),
        ]
    ):
        steps.append(add(f"f{index}", "p"))
        steps.append(submit(f"form {label}", f"f{index}", pairs))
    flags = [
        "1",
        "true",
        "TRUE",
        "yes",
        "on",
        "y",
        "t",
        "0",
        "false",
        "no",
        "off",
        "n",
        "",
        " 1 ",
        "maybe",
        "2",
        "-1",
        "\u0661",
    ]
    for index, flag in enumerate(flags):
        steps.append(add(f"a{index}", "p"))
        steps.append(
            submit(
                f"auto resubmit {flag!r} with text",
                f"a{index}",
                [("feedback_text", "continue"), ("auto_resubmit", flag)],
            )
        )
    for index, (label, pairs) in enumerate(
        [
            ("blank text", [("feedback_text", "  \n "), ("auto_resubmit", "1")]),
            ("no text", [("auto_resubmit", "1")]),
            (
                "with options",
                [
                    ("feedback_text", "go"),
                    ("selected_options", '["a"]'),
                    ("auto_resubmit", "1"),
                ],
            ),
            (
                "with blank options",
                [
                    ("feedback_text", "go"),
                    ("selected_options", '["  "]'),
                    ("auto_resubmit", "1"),
                ],
            ),
        ]
    ):
        steps.append(add(f"ar{index}", "p"))
        steps.append(submit(f"auto resubmit {label}", f"ar{index}", pairs))
    steps.append(add("up", "p"))
    steps.append(
        upload(
            "upload with text",
            "up",
            fields=[("feedback_text", "with pictures"), ("selected_options", '["x"]')],
            files=[
                file("image_0", PNG, filename="shot.png"),
                file("image_1", JPEG, filename="b.jpg", content_type="image/jpeg"),
            ],
        )
    )
    steps.append(add("up2", "p"))
    steps.append(
        upload(
            "upload only",
            "up2",
            files=[file("image_0", GIF, filename="a.gif", content_type="image/gif")],
        )
    )
    uploads: list[tuple[str, dict[str, Any]]] = [
        (
            "one of each type",
            {
                "files": [
                    file(f"image_{n}", data, filename=name, content_type=kind)
                    for n, (data, name, kind) in enumerate(
                        [
                            (PNG, "a.png", "image/png"),
                            (JPEG, "a.jpg", "image/jpeg"),
                            (GIF, "a.gif", "image/gif"),
                            (WEBP, "a.webp", "image/webp"),
                            (BMP, "a.bmp", "image/bmp"),
                        ]
                    )
                ]
            },
        ),
        (
            "a file that is no image",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", b"plain text", filename="a.png")],
            },
        ),
        ("a file under another name", {"files": [file("photo", PNG)]}),
        (
            "a file under another name and text",
            {"fields": [("feedback_text", "x")], "files": [file("photo", PNG)]},
        ),
        (
            "a file under another name and options",
            {"fields": [("selected_options", '["a"]')], "files": [file("photo", PNG)]},
        ),
        ("a file with no name", {"files": [file("image_0", PNG, filename="")]}),
        (
            "a part with no file name",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", PNG, filename=None)],
            },
        ),
        (
            "a file with no content type",
            {"files": [file("image_0", PNG, content_type=None)]},
        ),
        (
            "a file with a wrong content type",
            {"files": [file("image_0", PNG, content_type="text/plain")]},
        ),
        (
            "a dangerous extension",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", PNG, filename="a.exe")],
            },
        ),
        (
            "a double extension",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", PNG, filename="a.php.png")],
            },
        ),
        (
            "a path in the name",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", PNG, filename="..\\dir/evil name.png")],
            },
        ),
        (
            "a script in the file",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", PNG + b"<script>alert(1)</script>")],
            },
        ),
        (
            "an empty file",
            {"fields": [("feedback_text", "x")], "files": [file("image_0", b"")]},
        ),
        (
            "two files under one name",
            {
                "files": [
                    file("image_0", PNG, filename="first.png"),
                    file(
                        "image_0",
                        JPEG,
                        filename="second.jpg",
                        content_type="image/jpeg",
                    ),
                ]
            },
        ),
        (
            "a bad file then a good one",
            {"files": [file("image_0", b"text"), file("image_1", PNG)]},
        ),
        (
            "ten images",
            {
                "files": [
                    file(f"image_{n}", PNG, filename=f"{n}.png") for n in range(10)
                ]
            },
        ),
        (
            "eleven images",
            {
                "files": [
                    file(f"image_{n}", PNG, filename=f"{n}.png") for n in range(11)
                ]
            },
        ),
        (
            "a file over the size limit",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", ("repeat", "\x00", 10 * 1024 * 1024 + 1))],
            },
        ),
        (
            "a picture then a file over the size limit",
            {"files": [file("image_0", PNG), file("image_1", PNG[:48] + b"\x00" * 10)]},
        ),
        (
            "a nameless file",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", PNG, nameless=True)],
            },
        ),
        (
            "a nameless file after an image",
            {"files": [file("image_0", PNG), file("image_1", PNG, nameless=True)]},
        ),
        (
            "a nameless file before an image",
            {"files": [file("image_1", PNG, nameless=True), file("image_0", PNG)]},
        ),
        (
            "a nameless file and text",
            {
                "fields": [("feedback_text", "x")],
                "files": [file("image_0", PNG, nameless=True)],
            },
        ),
        ("an unusual field name", {"files": [file("image_", PNG)]}),
        ("an upper case field name", {"files": [file("IMAGE_0", PNG)]}),
        ("a field with a space", {"files": [file(" image_0", PNG)]}),
    ]
    for index, (label, parts) in enumerate(uploads):
        steps.append(add(f"u{index}", "p"))
        steps.append(upload(f"upload {label}", f"u{index}", **parts))
    big_text = "a" * 600_000
    form_type = "application/x-www-form-urlencoded"
    body_cases: list[tuple[str, Any]] = [
        (
            "json body",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body='{"feedback_text":"x"}',
                content_type=JSON_TYPE,
            ),
        ),
        ("no body", lambda i, t: request(i, f"/api/tasks/{t}/submit")),
        (
            "plain text body",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="feedback_text=x",
                content_type="text/plain",
            ),
        ),
        (
            "empty form body",
            lambda i, t: request(
                i, f"/api/tasks/{t}/submit", body="", content_type=form_type
            ),
        ),
        (
            "empty multipart body",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="",
                content_type="multipart/form-data; boundary=zz",
            ),
        ),
        (
            "multipart with no boundary",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="--zz\r\n",
                content_type="multipart/form-data",
            ),
        ),
        (
            "broken multipart",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body='--zz\r\nContent-Disposition: form-data; name="feedback_text"\r\n\r\nx',
                content_type="multipart/form-data; boundary=zz",
            ),
        ),
        (
            "form with an odd case type",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="feedback_text=x",
                content_type="Application/X-WWW-Form-Urlencoded",
            ),
        ),
        (
            "form with a charset",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="feedback_text=caf%E9",
                content_type=form_type + "; charset=latin-1",
            ),
        ),
        (
            "form with bad percent",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="feedback_text=%zz%",
                content_type=form_type,
            ),
        ),
        (
            "form with a plus",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="feedback_text=a+b%2Bc",
                content_type=form_type,
            ),
        ),
        (
            "form with semicolons",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="feedback_text=a;b=c",
                content_type=form_type,
            ),
        ),
        (
            "form with no equals",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="feedback_text",
                content_type=form_type,
            ),
        ),
        (
            "form with only an ampersand",
            lambda i, t: request(
                i, f"/api/tasks/{t}/submit", body="&", content_type=form_type
            ),
        ),
        (
            "form with a big text",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body=["feedback_text=", repeat("a", 600_000)],
                content_type=form_type,
            ),
        ),
        (
            "multipart text over its limit",
            lambda i, t: multipart_request(
                i, f"/api/tasks/{t}/submit", fields=[("feedback_text", big_text)]
            ),
        ),
        (
            "multipart text at its limit",
            lambda i, t: multipart_request(
                i, f"/api/tasks/{t}/submit", fields=[("feedback_text", "a" * 500_000)]
            ),
        ),
        (
            "multipart hundred small parts",
            lambda i, t: multipart_request(
                i, f"/api/tasks/{t}/submit", fields=[(f"f{n}", "v") for n in range(100)]
            ),
        ),
        (
            "multipart thousand and one parts",
            lambda i, t: multipart_request(
                i,
                f"/api/tasks/{t}/submit",
                fields=[(f"f{n}", "v") for n in range(1001)],
            ),
        ),
        (
            "over the limit",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="x",
                content_type=form_type,
                length=105_906_177,
            ),
        ),
        (
            "json over the limit",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="x",
                content_type=JSON_TYPE,
                length=105_906_177,
            ),
        ),
        (
            "no type over the limit",
            lambda i, t: request(
                i, f"/api/tasks/{t}/submit", body="x", length=105_906_177
            ),
        ),
        (
            "multipart over the limit",
            lambda i, t: request(
                i,
                f"/api/tasks/{t}/submit",
                body="x",
                content_type=MULTIPART_TYPE,
                length=105_906_177,
            ),
        ),
        ("get", lambda i, t: request(i, f"/api/tasks/{t}/submit", method="GET")),
        ("put", lambda i, t: request(i, f"/api/tasks/{t}/submit", method="PUT")),
        ("head", lambda i, t: request(i, f"/api/tasks/{t}/submit", method="HEAD")),
        ("trailing slash", lambda i, t: request(i, f"/api/tasks/{t}/submit/")),
        (
            "an answer after the others",
            lambda i, t: form_request(
                i, f"/api/tasks/{t}/submit", [("feedback_text", "finally")]
            ),
        ),
    ]
    for index, (label, build) in enumerate(body_cases):
        steps.append(add(f"body{index}", "p"))
        steps.append(build(f"body {label}", f"body{index}"))
    steps += [
        request(
            "over the limit for a missing task",
            "/api/tasks/gone/submit",
            body="x",
            content_type=form_type,
            length=105_906_177,
        ),
        request("empty id", "/api/tasks//submit"),
        request("encoded slash id", "/api/tasks/a%2Fb/submit"),
        request("encoded id", "/api/tasks/%E4%BB%BB/submit"),
        submit("answer a task twice", "body0", [("feedback_text", "again")]),
        remove("t2"),
        submit(
            "answer a task removed after it was answered",
            "t2",
            [("feedback_text", "x")],
        ),
    ]
    return play_module.scenario("task_submit", steps, max_tasks=1000)


def limits() -> dict[str, Any]:
    steps: list[dict[str, Any]] = [add("x", "p", timeout=100), add("y", "p")]
    steps += [
        create(f"create {n}", {"task_id": f"c{n}", "prompt": "p"}, watch=[])
        for n in range(62)
    ]
    steps += [
        request(
            f"extend {n}",
            "/api/tasks/x/extend",
            body='{"seconds":10,"reason":"typing"}',
            content_type=JSON_TYPE,
            watch=[],
        )
        for n in range(12)
    ]
    steps += [
        request(f"freeze {n}", f"/api/tasks/{'x' if n == 0 else 'y'}/freeze", watch=[])
        for n in range(12)
    ]
    steps += [
        request(f"activate {n}", "/api/tasks/y/activate", watch=[]) for n in range(62)
    ]
    steps += [
        request(f"close {n}", f"/api/tasks/c{n}/close", watch=[]) for n in range(32)
    ]
    steps += [
        form_request(
            f"submit {n}",
            f"/api/tasks/c{n + 40}/submit",
            [("feedback_text", "x")],
            watch=[],
        )
        for n in range(12)
    ]
    steps.append(advance(70))
    steps += [
        create("create after the window", {"task_id": "late", "prompt": "p"}, watch=[]),
        request(
            "extend after the window",
            "/api/tasks/x/extend",
            body='{"seconds":10}',
            content_type=JSON_TYPE,
            watch=[],
        ),
        request("close of a missing task counts", "/api/tasks/none/close", watch=[]),
    ]
    return play_module.scenario("limits", steps, max_tasks=1000, limiter=True)


def all_scenarios() -> list[dict[str, Any]]:
    return [
        create_fields(),
        create_options(),
        create_timeouts(),
        *[countdown(seconds) for seconds in (240, 0, 5, 10, 3600, 7200, -3)],
        prompt_images(),
        create_bodies(),
        create_limits(),
        extend_cases(),
        freeze_cases(),
        activate_cases(),
        close_cases(),
        submit_cases(),
        limits(),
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
    write_vectors("tasks_write_routes", data)


if __name__ == "__main__":
    main()
