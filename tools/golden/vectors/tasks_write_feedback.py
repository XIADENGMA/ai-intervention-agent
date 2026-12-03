"""Record what `POST /api/submit`, `POST /api/update` and `GET /api/feedback` answer.

These routes work on the single-task page, and `/api/submit` also answers a task of the queue. The
record after each request holds the page, so a script can see what an update replaced and what a
submit left behind. `tasks_write_routes.py` walks the routes of the tasks, and
`tasks_write_fuzz.py` plays random bodies. All three use `_tasks_write_play`.

`crates/ai-intervention-agent/tests/tasks_write_routes.rs` plays the same scripts on the Rust
router.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_write_play as play_module
import _uploads_images as pics
from _tasks_write_steps import (
    FORM_TYPE,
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
ANSWER = {"user_input": "earlier answer", "selected_options": ["a"], "images": []}
LANGUAGES = [
    "en",
    "zh-CN",
    "zh-TW",
    "fr",
    "en-US,en;q=0.9",
    "zh;q=0.5,en;q=0.8",
    "*",
    "",
]


def add(task_id: str, prompt: str = "", **fields: Any) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, **fields}


def complete(task_id: str, result: dict[str, Any]) -> dict[str, Any]:
    return {"op": "complete", "task_id": task_id, "result": result}


def advance(seconds: float) -> dict[str, Any]:
    return {"op": "advance", "seconds": seconds}


def update(request_id: str, value: Any, **fields: Any) -> dict[str, Any]:
    return json_request(request_id, "/api/update", value, **fields)


def submit_json(request_id: str, value: Any, **fields: Any) -> dict[str, Any]:
    return json_request(request_id, "/api/submit", value, **fields)


def feedback(request_id: str, **fields: Any) -> dict[str, Any]:
    return request(request_id, "/api/feedback", method="GET", **fields)


OLD_PAGE = {
    "prompt": "old prompt",
    "options": ["old option"],
    "task_id": "old-id",
    "timeout": 77,
    "feedback": {"user_input": "old answer", "selected_options": [], "images": []},
}

RAW_TIMEOUTS = [
    "0",
    "-1",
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
    "-0.5",
    "0.0",
    "1e3",
    "1e30",
    "-1e30",
    '"30"',
    '" 30 "',
    '"+30"',
    '"-5"',
    '"1_0"',
    '"\u0663\u0660"',
    '"\uff13\uff10"',
    '"0x10"',
    '"1e3"',
    '"abc"',
    '""',
    '"3.5"',
    "true",
    "false",
    "null",
    "[]",
    "{}",
    "[30]",
]


def update_cases() -> dict[str, Any]:
    path = "/api/update"
    steps: list[dict[str, Any]] = [
        feedback("feedback before the update"),
        update("minimal", {"prompt": "hello"}),
        feedback("feedback after the update"),
        update(
            "everything",
            {
                "prompt": "Choose",
                "predefined_options": ["a", "b"],
                "task_id": "t-1",
                "auto_resubmit_timeout": 30,
            },
        ),
        update("again with nothing", {"prompt": "again"}),
        update("empty prompt", {"prompt": ""}),
        update("blank prompt", {"prompt": " \n\t "}),
        update("padded prompt keeps its space", {"prompt": "  padded  "}),
        update("wide prompt", {"prompt": "\u4e2d\u6587 \U0001f600"}),
        update("a long prompt", {"prompt": "x" * 1_000_000}),
        update("a prompt a character over", {"prompt": "y" * 1_000_001}),
        update("a prompt far over", {"prompt": "z" * 1_500_000}),
        update("a wide prompt over", {"prompt": "\u4e2d" * 1_000_001}),
        update("an emoji prompt over", {"prompt": "\U0001f600" * 1_000_001}),
    ]
    for index, value in enumerate([5, 1.5, True, False, None, [], ["p"], {}, {"a": 1}]):
        steps.append(update(f"prompt value {index}", {"prompt": value}))
    steps += [
        update("no prompt", {}),
        update("no prompt and a bad option list", {"predefined_options": 5}),
        update(
            "bad prompt and a bad option list", {"prompt": 5, "predefined_options": 5}
        ),
        update(
            "bad option list and a bad timeout",
            {"prompt": "p", "predefined_options": 5, "auto_resubmit_timeout": "x"},
        ),
        update("only a task id", {"task_id": "x"}),
    ]
    options_cases: list[tuple[str, Any]] = [
        ("plain", ["a", "b", "c"]),
        ("padded", ["  a  ", "\tb\n", "\u3000c\u3000"]),
        ("blank", ["a", "", "  ", "\n", "b"]),
        ("not strings", ["a", 5, None, True, ["x"], {"y": 1}, 1.5, "b"]),
        ("repeats", ["a", "a", " a "]),
        ("long", ["c" * 500, "d" * 501, "e" * 1000, "f" * 499]),
        ("long after strip", ["  " + "g" * 500 + "  ", " " + "h" * 501 + " "]),
        ("wide long", ["\u4e2d" * 501, "\U0001f600" * 501]),
        ("empty", []),
        ("null", None),
        ("a string", "abc"),
        ("a number", 5),
        ("a float", 1.5),
        ("true", True),
        ("an object", {"a": "b"}),
        ("many", [f"option {n}" for n in range(120)]),
    ]
    for label, value in options_cases:
        steps.append(
            update(
                f"options {label}",
                {"prompt": "p", "predefined_options": value},
                headers={},
            )
        )
    task_ids: list[tuple[str, Any]] = [
        ("plain", "x"),
        ("padded", "  x  "),
        ("nbsp", "\u00a0x\u00a0"),
        ("empty", ""),
        ("blank", "   "),
        ("null", None),
        ("int", 5),
        ("big int", 12345678901234),
        ("negative", -3),
        ("float", 1.5),
        ("whole float", 2.0),
        ("exponent", 1e16),
        ("small", 1e-7),
        ("true", True),
        ("false", False),
        ("list", ["a", 1, None]),
        ("empty list", []),
        ("object", {"a": 1, "b": [True, None]}),
        ("nested", {"k": {"n": "v"}}),
        ("quote", ["it's", 'say "hi"']),
        ("wide", "\u4efb\u52a1"),
        ("slash", "a/b"),
        ("not in the queue", "ghost"),
    ]
    for label, value in task_ids:
        steps.append(update(f"task id {label}", {"prompt": "p", "task_id": value}))
    for raw in RAW_TIMEOUTS:
        steps.append(
            request(
                f"timeout {raw}",
                path,
                body=f'{{"prompt":"p","auto_resubmit_timeout":{raw}}}',
                content_type=JSON_TYPE,
            )
        )
    steps += [
        update("a legacy timeout key is ignored", {"prompt": "p", "timeout": 50}),
        update("timeout after a null", {"prompt": "p", "auto_resubmit_timeout": 50}),
        update("no timeout after an explicit one", {"prompt": "p"}),
        update(
            "extra keys", {"prompt": "p", "x": 1, "predefined_options_defaults": [True]}
        ),
        update("the older key for options", {"prompt": "p", "options": ["a"]}),
        update("the older key for prompt", {"message": "p"}),
    ]
    for index, language in enumerate(LANGUAGES):
        headers = {"Accept-Language": language}
        steps.append(
            update(f"language {language!r} missing prompt", {}, headers=headers)
        )
        steps.append(
            update(f"language {language!r} bad prompt", {"prompt": 5}, headers=headers)
        )
        steps.append(
            update(
                f"language {language!r} bad options",
                {"prompt": "p", "predefined_options": 1},
                headers=headers,
            )
        )
        steps.append(
            update(
                f"language {language!r} bad timeout",
                {"prompt": "p", "auto_resubmit_timeout": "x"},
                headers=headers,
            )
        )
        steps.append(
            update(
                f"language {language!r} ok", {"prompt": f"p{index}"}, headers=headers
            )
        )
        steps.append(
            request(
                f"language {language!r} bad json",
                path,
                body="{",
                content_type=JSON_TYPE,
                headers=headers,
            )
        )
        steps.append(
            request(
                f"language {language!r} bad body",
                path,
                body="[]",
                content_type=JSON_TYPE,
                headers=headers,
            )
        )
    steps += [
        request("no body", path),
        request("no content type", path, body='{"prompt":"p"}'),
        request("text plain", path, body='{"prompt":"p"}', content_type="text/plain"),
        request("form", path, body="prompt=p", content_type=FORM_TYPE),
        request("empty json", path, body="", content_type=JSON_TYPE),
        request(
            "charset",
            path,
            body='{"prompt":"c"}',
            content_type="application/json; charset=utf-8",
        ),
        request(
            "vendor type",
            path,
            body='{"prompt":"v"}',
            content_type="application/vnd.api+json",
        ),
        request(
            "bom",
            path,
            body=b"\xef\xbb\xbf" + b'{"prompt":"b"}',
            content_type=JSON_TYPE,
        ),
        request(
            "utf-16",
            path,
            body='{"prompt":"u"}'.encode("utf-16"),
            content_type=JSON_TYPE,
        ),
        request("not utf-8", path, body=b'{"prompt":"\xff"}', content_type=JSON_TYPE),
        request(
            "a lone surrogate",
            path,
            body='{"prompt":"a\\ud800b"}',
            content_type=JSON_TYPE,
        ),
        request("an array", path, body="[]", content_type=JSON_TYPE),
        request("a number", path, body="5", content_type=JSON_TYPE),
        request("a string", path, body='"x"', content_type=JSON_TYPE),
        request("null", path, body="null", content_type=JSON_TYPE),
        request(
            "trailing garbage", path, body='{"prompt":"p"} x', content_type=JSON_TYPE
        ),
        request(
            "duplicate keys",
            path,
            body='{"prompt":"first","prompt":"second"}',
            content_type=JSON_TYPE,
        ),
        request(
            "deep nesting",
            path,
            body=['{"prompt":"p","x":', repeat("[", 300), repeat("]", 300), "}"],
            content_type=JSON_TYPE,
        ),
        request(
            "over the limit",
            path,
            body="{}",
            content_type=JSON_TYPE,
            length=105_906_177,
        ),
        request(
            "form over the limit",
            path,
            body="a",
            content_type=FORM_TYPE,
            length=105_906_177,
        ),
        request("get", path, method="GET"),
        request("put", path, method="PUT"),
        request("delete", path, method="DELETE"),
        request("head", path, method="HEAD"),
        request("trailing slash", path + "/"),
        request("upper case", "/api/Update"),
        update(
            "last",
            {"prompt": "the last one", "predefined_options": ["z"], "task_id": "end"},
        ),
    ]
    return play_module.scenario("update", steps, page=OLD_PAGE, max_tasks=10)


def update_countdown(seconds: int) -> dict[str, Any]:
    steps = [
        update("default", {"prompt": "p"}),
        update("explicit", {"prompt": "p", "auto_resubmit_timeout": 50}),
        update("explicit zero", {"prompt": "p", "auto_resubmit_timeout": 0}),
        update("default again", {"prompt": "p"}),
    ]
    return play_module.scenario(
        f"update_countdown_{seconds}".replace("-", "minus"),
        steps,
        frontend_countdown=seconds,
    )


def submit_json_cases() -> dict[str, Any]:
    options_cases: list[tuple[str, Any]] = [
        ("plain", ["a", "b"]),
        ("padded", ["  a  ", "\tb\n"]),
        ("blank", ["a", "", "  ", "b"]),
        ("repeats", ["a", "a", " a ", "b"]),
        ("null items", [None, "a", None]),
        ("numbers", [1, 2.5, -3, 1e16, 1e-7, 2.0, 10**15]),
        ("booleans", [True, False]),
        ("lists", [["a", 1], [], [[None]]]),
        ("objects", [{"a": 1}, {}, {"b": [True, None, "x"]}]),
        ("quotes", [["it's"], ['say "hi"'], {"it's": "x"}]),
        ("wide", ["\u4e2d\u6587", "\U0001f600", "e\u0301"]),
        ("long", ["x" * 10_003, "y" * 10_004, "z" * 10_000]),
        ("long after strip", [" " + "x" * 10_003 + " ", " " + "y" * 10_004 + " "]),
        ("fifty", [f"o{n}" for n in range(50)]),
        ("sixty", [f"o{n}" for n in range(60)]),
        ("sixty with repeats", [f"o{n % 55}" for n in range(120)]),
        ("blanks before the cap", ["", *[f"o{n}" for n in range(55)]]),
        ("empty", []),
        ("null", None),
        ("a string", "abc"),
        ("a number", 5),
        ("an object", {"a": "b"}),
        ("true", True),
    ]
    steps: list[dict[str, Any]] = [
        add("a", "first"),
        add("b", "second"),
        add("c", "third"),
        add("d", "fourth"),
        feedback("nothing yet"),
        submit_json("active task", {"feedback_text": "hello"}),
        feedback("read the answer"),
        feedback("read it again"),
        submit_json("next active task", {"feedback_text": "second answer"}),
        submit_json("a named task", {"task_id": "c", "feedback_text": "named"}),
        submit_json(
            "a padded task id", {"task_id": "  d  ", "feedback_text": "padded id"}
        ),
        submit_json("no active task", {"feedback_text": "only on the page"}),
        feedback("read the page answer"),
        submit_json("unknown task", {"task_id": "nope", "feedback_text": "x"}),
        submit_json("answered task", {"task_id": "c", "feedback_text": "again"}),
        feedback("nothing was left by the refused ones"),
    ]
    for label, value in options_cases:
        steps.append(
            submit_json(
                f"options {label}", {"feedback_text": "x", "selected_options": value}
            )
        )
    text_cases: list[tuple[str, dict[str, Any]]] = [
        ("empty object", {}),
        ("text", {"feedback_text": "hello"}),
        ("padded text", {"feedback_text": "  hello  \n"}),
        ("blank text", {"feedback_text": " \t\n "}),
        ("empty text", {"feedback_text": ""}),
        ("crlf", {"feedback_text": "a\r\nb\rc\nd"}),
        ("wide text", {"feedback_text": "\u4e2d\u6587 \U0001f600"}),
        ("legacy text", {"user_input": "legacy"}),
        ("both texts", {"feedback_text": "new", "user_input": "old"}),
        ("null text and legacy", {"feedback_text": None, "user_input": "old"}),
        ("empty text and legacy", {"feedback_text": "", "user_input": "old"}),
        ("blank text and legacy", {"feedback_text": " ", "user_input": "old"}),
        ("null legacy only", {"user_input": None}),
        ("null both", {"feedback_text": None, "user_input": None}),
        ("number text", {"feedback_text": 5}),
        ("list text", {"feedback_text": ["a"]}),
        ("object text", {"feedback_text": {"a": 1}}),
        ("true text", {"feedback_text": True}),
        ("false text", {"feedback_text": False}),
        ("float text", {"feedback_text": 1.5}),
        ("number legacy", {"user_input": 5}),
        ("number legacy and a good text", {"feedback_text": "x", "user_input": 5}),
        ("number id", {"task_id": 5, "feedback_text": "x"}),
        ("list id", {"task_id": ["a"], "feedback_text": "x"}),
        ("true id", {"task_id": True, "feedback_text": "x"}),
        ("null id", {"task_id": None, "feedback_text": "x"}),
        ("empty id", {"task_id": "", "feedback_text": "x"}),
        ("blank id", {"task_id": "   ", "feedback_text": "x"}),
        ("three bad fields", {"task_id": 1, "feedback_text": 2, "user_input": 3}),
        ("two bad fields", {"user_input": 3, "task_id": 1}),
        (
            "images",
            {"feedback_text": "x", "images": [{"data": "QUJD", "filename": "a.png"}]},
        ),
        (
            "odd images",
            {"feedback_text": "x", "images": [1, "two", None, [3], {"a": {"b": 1}}]},
        ),
        ("images not a list", {"feedback_text": "x", "images": {"data": "x"}}),
        ("images null", {"feedback_text": "x", "images": None}),
        ("images empty", {"feedback_text": "x", "images": []}),
        ("images string", {"feedback_text": "x", "images": "abc"}),
        ("extra keys", {"feedback_text": "x", "extra": 1, "auto_resubmit": True}),
        ("only options", {"selected_options": ["a"]}),
        ("only images", {"images": [1]}),
    ]
    for label, value in text_cases:
        steps.append(submit_json(f"json {label}", value))
        steps.append(feedback(f"read after {label}"))
    for index, language in enumerate(LANGUAGES):
        headers = {"Accept-Language": language}
        steps.append(
            submit_json(
                f"language {language!r} not text", {"feedback_text": 5}, headers=headers
            )
        )
        steps.append(
            submit_json(
                f"language {language!r} ok",
                {"feedback_text": f"l{index}"},
                headers=headers,
            )
        )
        steps.append(
            request(
                f"language {language!r} bad json",
                "/api/submit",
                body="{",
                content_type=JSON_TYPE,
                headers=headers,
            )
        )
        steps.append(
            request(
                f"language {language!r} bad body",
                "/api/submit",
                body="[]",
                content_type=JSON_TYPE,
                headers=headers,
            )
        )
        steps.append(
            form_request(
                f"language {language!r} no answer",
                "/api/submit",
                [("x", "y")],
                headers=headers,
            )
        )
        steps.append(
            submit_json(
                f"language {language!r} unknown task",
                {"task_id": "nope"},
                headers=headers,
            )
        )
    path = "/api/submit"
    steps += [
        request("no body", path),
        request("no content type", path, body='{"feedback_text":"x"}'),
        request(
            "text plain", path, body='{"feedback_text":"x"}', content_type="text/plain"
        ),
        request("empty json", path, body="", content_type=JSON_TYPE),
        request("empty form", path, body="", content_type=FORM_TYPE),
        request("empty multipart", path, body="", content_type=MULTIPART_TYPE),
        request(
            "bom",
            path,
            body=b"\xef\xbb\xbf" + b'{"feedback_text":"bom"}',
            content_type=JSON_TYPE,
        ),
        request(
            "utf-16",
            path,
            body='{"feedback_text":"u16"}'.encode("utf-16"),
            content_type=JSON_TYPE,
        ),
        request(
            "not utf-8", path, body=b'{"feedback_text":"\xff"}', content_type=JSON_TYPE
        ),
        request(
            "a lone surrogate",
            path,
            body='{"feedback_text":"a\\ud800b"}',
            content_type=JSON_TYPE,
        ),
        request("an array", path, body="[]", content_type=JSON_TYPE),
        request("a number", path, body="5", content_type=JSON_TYPE),
        request("null", path, body="null", content_type=JSON_TYPE),
        request(
            "trailing garbage",
            path,
            body='{"feedback_text":"x"} y',
            content_type=JSON_TYPE,
        ),
        request(
            "duplicate keys",
            path,
            body='{"feedback_text":"first","feedback_text":"second"}',
            content_type=JSON_TYPE,
        ),
        request(
            "deep nesting",
            path,
            body=['{"feedback_text":"x","y":', repeat("[", 300), repeat("]", 300), "}"],
            content_type=JSON_TYPE,
        ),
        request(
            "a big answer",
            path,
            body=['{"feedback_text":"', repeat("w", 2_000_000), '"}'],
            content_type=JSON_TYPE,
        ),
        request(
            "over the limit",
            path,
            body="{}",
            content_type=JSON_TYPE,
            length=105_906_177,
        ),
        request("over the limit with no type", path, body="x", length=105_906_177),
        request(
            "over the limit as a form",
            path,
            body="a=b",
            content_type=FORM_TYPE,
            length=105_906_177,
        ),
        request("get", path, method="GET"),
        request("put", path, method="PUT"),
        request("head", path, method="HEAD"),
        request("trailing slash", path + "/"),
        feedback("the last read"),
    ]
    return play_module.scenario("submit_json", steps, max_tasks=1000)


def submit_form_cases() -> dict[str, Any]:
    path = "/api/submit"

    def upload(request_id: str, **parts: Any) -> dict[str, Any]:
        return multipart_request(request_id, path, **parts)

    form_cases: list[tuple[str, list[tuple[str, str]]]] = [
        ("text", [("feedback_text", "hello \r\nworld\rend\n")]),
        ("padded text", [("feedback_text", "  padded  ")]),
        ("empty text is an answer", [("feedback_text", "")]),
        ("options", [("selected_options", '["a"," b ","","a",5,null]')]),
        (
            "options and text",
            [("feedback_text", "x"), ("selected_options", '["a","b"]')],
        ),
        ("options not an array", [("selected_options", '{"a":1}')]),
        ("options not json", [("selected_options", "[a")]),
        ("options a string", [("selected_options", '"a"')]),
        ("options null", [("selected_options", "null")]),
        ("options empty", [("selected_options", "")]),
        ("options deep", [("selected_options", "[" * 400 + "]" * 400)]),
        ("options huge integer", [("selected_options", "[" + "9" * 5000 + "]")]),
        ("options lone surrogate", [("selected_options", '["a\\ud800"]')]),
        (
            "options fifty",
            [("selected_options", str([f"o{n}" for n in range(60)]).replace("'", '"'))],
        ),
        ("a task id", [("task_id", "a"), ("feedback_text", "for a")]),
        ("a padded task id", [("task_id", "  b  "), ("feedback_text", "for b")]),
        ("an unknown task id", [("task_id", "nope"), ("feedback_text", "x")]),
        ("a blank task id", [("task_id", "   "), ("feedback_text", "x")]),
        ("an answered task id", [("task_id", "a"), ("feedback_text", "again")]),
        ("only a task id", [("task_id", "c")]),
        ("no fields", []),
        ("unknown field", [("foo", "bar")]),
        ("only auto resubmit", [("auto_resubmit", "1")]),
        ("two texts", [("feedback_text", "first"), ("feedback_text", "second")]),
        ("wide text", [("feedback_text", "\u4e2d\u6587 \U0001f600")]),
        ("a lone cr", [("feedback_text", "\r")]),
        ("a form with the json fields", [("images", "[1]"), ("feedback_text", "x")]),
    ]
    steps: list[dict[str, Any]] = [
        add("a", "first"),
        add("b", "second"),
        add("c", "third"),
        add("d", "fourth"),
    ]
    for label, pairs in form_cases:
        steps.append(form_request(f"form {label}", path, pairs))
        steps.append(feedback(f"read after {label}"))
    uploads: list[tuple[str, dict[str, Any]]] = [
        ("one picture", {"files": [file("image_0", PNG, filename="shot.png")]}),
        (
            "one picture and text",
            {
                "fields": [
                    ("feedback_text", "with a picture"),
                    ("selected_options", '["x"]'),
                ],
                "files": [file("image_0", PNG, filename="shot.png")],
            },
        ),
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
            "a task id and a picture",
            {"fields": [("task_id", "d")], "files": [file("image_0", PNG)]},
        ),
        (
            "an unknown task id and a picture",
            {
                "fields": [("task_id", "nope"), ("feedback_text", "x")],
                "files": [file("image_0", PNG)],
            },
        ),
        ("an unusual field name", {"files": [file("image_", PNG)]}),
        ("an upper case field name", {"files": [file("IMAGE_0", PNG)]}),
        (
            "the same picture twice",
            {
                "files": [
                    file("image_0", PNG, filename="same.png"),
                    file("image_1", PNG, filename="same.png"),
                ]
            },
        ),
    ]
    for label, parts in uploads:
        steps.append(upload(f"upload {label}", **parts))
        steps.append(feedback(f"read after {label}"))
    steps += [
        request(
            "odd case type",
            path,
            body="feedback_text=x",
            content_type="Application/X-WWW-Form-Urlencoded",
        ),
        request(
            "form with a charset",
            path,
            body="feedback_text=caf%E9",
            content_type=FORM_TYPE + "; charset=latin-1",
        ),
        request(
            "form with bad percent",
            path,
            body="feedback_text=%zz%",
            content_type=FORM_TYPE,
        ),
        request(
            "form with a plus",
            path,
            body="feedback_text=a+b%2Bc",
            content_type=FORM_TYPE,
        ),
        request("form with only an ampersand", path, body="&", content_type=FORM_TYPE),
        request(
            "form with a big text",
            path,
            body=["feedback_text=", repeat("a", 600_000)],
            content_type=FORM_TYPE,
        ),
        upload(
            "multipart text over its limit", fields=[("feedback_text", "a" * 600_000)]
        ),
        upload(
            "multipart text at its limit", fields=[("feedback_text", "a" * 500_000)]
        ),
        upload(
            "a thousand and one small parts",
            fields=[(f"f{n}", "v") for n in range(1001)],
        ),
        request(
            "broken multipart",
            path,
            body='--zz\r\nContent-Disposition: form-data; name="feedback_text"\r\n\r\nx',
            content_type="multipart/form-data; boundary=zz",
        ),
        request(
            "multipart with no boundary",
            path,
            body="--zz\r\n",
            content_type="multipart/form-data",
        ),
        feedback("the last read"),
    ]
    return play_module.scenario("submit_form", steps, max_tasks=1000)


def feedback_cases() -> dict[str, Any]:
    path = "/api/feedback"
    steps: list[dict[str, Any]] = [
        feedback("a preset answer, once"),
        feedback("a preset answer, twice"),
        feedback("waiting"),
        request("head", path, method="HEAD"),
        request("post", path, method="POST"),
        request("put", path, method="PUT"),
        request("delete", path, method="DELETE"),
        request("trailing slash", path + "/"),
        request("query is ignored", path + "?x=1&y=2"),
        request("upper case", "/api/Feedback"),
        request("with a body", path, method="GET", body="x", content_type="text/plain"),
        submit_json("submit", {"feedback_text": "answer"}),
        request("head keeps the answer", path, method="HEAD"),
        request("get takes the answer", path, method="GET"),
        update("update", {"prompt": "next"}),
        feedback("after the update"),
        submit_json(
            "submit with images", {"feedback_text": "x", "images": [{"data": "QQ=="}]}
        ),
        update("update drops the answer", {"prompt": "next"}),
        feedback("the answer is gone"),
        submit_json("submit again", {"feedback_text": "answer two"}),
        submit_json("submit a third", {"feedback_text": "answer three"}),
        feedback("the last answer"),
        feedback("nothing"),
    ]
    page = {
        "prompt": "p",
        "feedback": {"user_input": "preset", "selected_options": ["a"], "images": []},
    }
    return play_module.scenario("feedback", steps, page=page, max_tasks=10)


def empty_answer_page() -> dict[str, Any]:
    steps = [
        feedback("an empty answer is no answer"),
        feedback("it was cleared"),
    ]
    return play_module.scenario("feedback_empty_answer", steps, page={"feedback": {}})


def limits_default() -> dict[str, Any]:
    steps: list[dict[str, Any]] = []
    steps += [feedback(f"burst {n}") for n in range(12)]
    steps.append(advance(1))
    steps += [feedback(f"next second {n}") for n in range(3)]
    steps += [update(f"update burst {n}", {"prompt": "p"}) for n in range(12)]
    steps.append(advance(1))
    steps += [update(f"update next second {n}", {"prompt": "p"}) for n in range(3)]
    for second in range(60):
        steps.append(advance(1))
        steps += [feedback(f"minute {second}.{n}") for n in range(2)]
    steps.append(advance(60))
    steps += [feedback("a new minute")]
    steps += [submit_json(f"submit {n}", {"feedback_text": "x"}) for n in range(62)]
    steps.append(advance(60))
    steps += [submit_json("submit after the window", {"feedback_text": "x"})]
    steps += [
        form_request(f"form submit {n}", "/api/submit", [("feedback_text", "x")])
        for n in range(3)
    ]
    return play_module.scenario("limits_feedback", steps, limiter=True)


def all_scenarios() -> list[dict[str, Any]]:
    return [
        update_cases(),
        *[update_countdown(seconds) for seconds in (240, 0, 5, 10, 3600, 7200, -3)],
        submit_json_cases(),
        submit_form_cases(),
        feedback_cases(),
        empty_answer_page(),
        limits_default(),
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
    write_vectors("tasks_write_feedback", data)


if __name__ == "__main__":
    main()
