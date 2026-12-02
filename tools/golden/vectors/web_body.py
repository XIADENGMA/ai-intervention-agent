"""Record vectors for `web::body`: the JSON body readers, the 413 answer and the text helpers.

Sets:

- `bodies`: `require_json_object` and `optional_json_object` for a `Content-Type`, a body and an
  `Accept-Language`. The body is base64, because some bodies are not text.
- `too_large`: `request_too_large_response` for a path, a `Content-Length` and a language, with
  the limits of the real app.
- `not_text`: `fields_that_are_not_text`.
- `line_breaks`: `normalize_line_breaks`.
- `invalid_value`: `invalid_value_response`.

Decision D1 is left out on purpose: a document with NaN, Infinity or an integer over 64 bits is
accepted by Python and refused by Rust. The generators never make one.
"""

from __future__ import annotations

import base64
import json
import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

import flask  # noqa: E402
from werkzeug.exceptions import RequestEntityTooLarge  # noqa: E402

from ai_intervention_agent.web_ui_routes._request_body import (  # noqa: E402
    MAX_TEXT_FIELD_BYTES,
    BoundedJSONProvider,
    InvalidRequestBody,
    fields_that_are_not_text,
    invalid_value_response,
    normalize_line_breaks,
    optional_json_object,
    request_too_large_response,
    require_json_object,
)
from ai_intervention_agent.web_ui_routes._upload_helpers import (  # noqa: E402
    MAX_TOTAL_UPLOAD_BYTES,
)

MAX_CONTENT_LENGTH = MAX_TOTAL_UPLOAD_BYTES + 1024 * 1024

APP = flask.Flask("web_body_recorder")
APP.json = BoundedJSONProvider(APP)
APP.config["MAX_CONTENT_LENGTH"] = MAX_CONTENT_LENGTH
APP.config["MAX_FORM_MEMORY_SIZE"] = MAX_TEXT_FIELD_BYTES

CONTENT_TYPES: list[str | None] = [
    None,
    "application/json",
    "application/json; charset=utf-8",
    "application/json;charset=latin-1",
    "application/json;",
    " application/json ",
    "application/json ; charset=utf-8",
    "APPLICATION/JSON",
    "Application/Json",
    "application/vnd.api+json",
    "application/+json",
    "application/x+jsonx",
    "application/json5",
    "text/json",
    "text/plain",
    "text/plain; charset=utf-8",
    "application/x-www-form-urlencoded",
    "multipart/form-data; boundary=x",
    "application/octet-stream",
    "json",
    "*/*",
]

LANGUAGES: list[str | None] = [None, "zh-CN", "zh-TW", "en", "fr", "zh-CN,en;q=0.5"]


def deep_array(levels: int) -> bytes:
    return b"[" * levels + b"]" * levels


def deep_object(levels: int) -> bytes:
    return b'{"a":' * levels + b"1" + b"}" * levels


BODIES: list[tuple[str, bytes]] = [
    ("empty", b""),
    ("blank", b"   "),
    ("object", b"{}"),
    ("object with a key", b'{"a": 1}'),
    ("object, two keys", b'{"a": 1, "b": [true, null, "x"]}'),
    ("object padded", b'  \n{"a":1}\n '),
    ("array", b"[]"),
    ("array of objects", b'[{"a":1}]'),
    ("null", b"null"),
    ("number", b"1"),
    ("float", b"1.5"),
    ("string", b'"s"'),
    ("true", b"true"),
    ("false", b"false"),
    ("open brace", b"{"),
    ("trailing comma", b'{"a":1,}'),
    ("single quotes", b"{'a':1}"),
    ("comment", b'{"a":1}//x'),
    ("two documents", b'{"a":1}{"b":2}'),
    ("trailing text", b'{"a":1} x'),
    ("duplicate keys", b'{"a":1,"a":2}'),
    ("key order", b'{"z":1,"a":2,"m":3}'),
    ("escaped quote", b'{"a":"x\\"y"}'),
    ("escaped unicode", b'{"a":"\\u00e9\\u4e2d"}'),
    ("raw unicode", '{"a":"\u00e9\u4e2d\U0001f600"}'.encode()),
    ("surrogate pair", b'{"a":"\\ud83d\\ude00"}'),
    ("lone high surrogate", b'{"a":"\\ud800"}'),
    ("lone low surrogate", b'{"a":"\\udc00"}'),
    ("lone surrogate in key", b'{"\\ud800":1}'),
    ("surrogate keys collide", b'{"\\ud800":1,"\\udc00":2}'),
    ("surrogate then letter", b'{"a":"\\ud800a"}'),
    ("control character", b'{"a":"x\ty"}'),
    ("control character escaped", b'{"a":"x\\ty"}'),
    ("nul byte", b'{"a":"\x00"}'),
    ("utf-8 bom", b'\xef\xbb\xbf{"a":1}'),
    ("utf-16 le bom", b'\xff\xfe{\x00"\x00a\x00"\x00:\x001\x00}\x00'),
    ("utf-16 be bom", b'\xfe\xff\x00{\x00"\x00a\x00"\x00:\x001\x00}'),
    ("utf-16 le", b'{\x00"\x00a\x00"\x00:\x001\x00}\x00'),
    ("utf-16 be", b'\x00{\x00"\x00a\x00"\x00:\x001\x00}'),
    ("utf-32 le", '{"a":1}'.encode("utf-32-le")),
    ("utf-32 be", '{"a":1}'.encode("utf-32-be")),
    ("invalid utf-8", b'{"a":"\xff"}'),
    ("lone continuation byte", b'{"a":"\x80"}'),
    ("utf-8 surrogate bytes", b'{"a":"\xed\xa0\x80"}'),
    ("latin-1 text", '{"a":"\u00e9"}'.encode("latin-1")),
    ("depth 31 arrays", deep_array(31)),
    ("depth 32 arrays", deep_array(32)),
    ("depth 33 arrays", deep_array(33)),
    ("depth 32 objects", deep_object(32)),
    ("depth 33 objects", deep_object(33)),
    ("depth 31 in an object", b'{"a":' + deep_array(31) + b"}"),
    ("depth 32 in an object", b'{"a":' + deep_array(32) + b"}"),
    ("depth 5000 arrays", deep_array(5000)),
    ("a long text", b'{"a":"' + b"x" * 100_000 + b'"}'),
    ("many keys", b"{" + b",".join(b'"k%d":%d' % (i, i) for i in range(300)) + b"}"),
    ("leading zero", b'{"a":01}'),
    ("plus sign", b'{"a":+1}'),
    ("hex", b'{"a":0x1}'),
    ("exponent", b'{"a":1e3}'),
    ("negative zero", b'{"a":-0}'),
    ("big but safe", b'{"a":9007199254740993}'),
]


def random_value(rng: random.Random, depth: int) -> Any:
    kind = rng.random()
    if depth <= 0 or kind < 0.35:
        return rng.choice(
            [
                None,
                True,
                False,
                rng.randint(-1000, 1000),
                rng.uniform(-1e6, 1e6),
                rng.choice(["", "x", "a b", "\u00e9", "\u4e2d\u6587", "\U0001f600"]),
                "".join(rng.choice('ab\\"/\n\t\u00e9\u2028 ') for _ in range(8)),
            ]
        )
    if kind < 0.7:
        return {
            rng.choice(["a", "b", "c", "key", "\u00e9", f"k{rng.randint(0, 9)}"]): (
                random_value(rng, depth - 1)
            )
            for _ in range(rng.randint(0, 4))
        }
    return [random_value(rng, depth - 1) for _ in range(rng.randint(0, 4))]


def random_bodies(rng: random.Random, count: int) -> list[tuple[str, bytes]]:
    out = []
    for index in range(count):
        value = random_value(rng, rng.randint(0, 5))
        if rng.random() < 0.7 and not isinstance(value, dict):
            value = {"v": value}
        text = json.dumps(
            value,
            ensure_ascii=rng.random() < 0.5,
            separators=rng.choice([(",", ":"), (", ", ": ")]),
        )
        data = text.encode("utf-8")
        roll = rng.random()
        if roll < 0.2 and data:
            data = data[: rng.randint(0, len(data) - 1)]
        elif roll < 0.3:
            at = rng.randint(0, len(data))
            data = (
                data[:at]
                + rng.choice([b",", b"}", b"]", b'"', b"\xff", b"\\"])
                + data[at:]
            )
        elif roll < 0.35:
            data = b"\xef\xbb\xbf" + data
        out.append((f"random {index}", data))
    return out


def outcome(read: Any) -> dict[str, Any]:
    try:
        return {"ok": read()}
    except InvalidRequestBody as exc:
        return {"error": exc.error, "message": exc.message}


def record_bodies(rng: random.Random) -> list[dict[str, Any]]:
    cases = []

    def add(note: str, content_type: str | None, data: bytes, language: str | None):
        headers = {"Accept-Language": language} if language else {}
        with APP.test_request_context(
            "/api/x",
            method="POST",
            data=data,
            content_type=content_type,
            headers=headers,
        ):
            required = outcome(require_json_object)
        with APP.test_request_context(
            "/api/x",
            method="POST",
            data=data,
            content_type=content_type,
            headers=headers,
        ):
            optional = outcome(optional_json_object)
        cases.append(
            {
                "note": note,
                "content_type": content_type,
                "b64": base64.b64encode(data).decode("ascii"),
                "language": language,
                "require": required,
                "optional": optional,
            }
        )

    for note, data in BODIES:
        for content_type in ("application/json", None, "text/plain"):
            add(note, content_type, data, None)
    for content_type in CONTENT_TYPES:
        for data in (b"{}", b'{"a":1}', b"[]", b"{", b""):
            add("content type", content_type, data, None)
    for language in LANGUAGES:
        for data in (b"[]", b"{", b"", b'{"a":1}'):
            for content_type in ("application/json", "text/plain"):
                add("language", content_type, data, language)
    for note, data in random_bodies(rng, 400):
        add(
            note, rng.choice(["application/json", "application/json", None]), data, None
        )
    return cases


def record_too_large(rng: random.Random) -> list[dict[str, Any]]:
    paths = [
        "/api/submit",
        "/api/",
        "/api",
        "/apiary",
        "/api/tasks/x/submit",
        "/",
        "/x",
        "/API/submit",
        "/metrics",
        "/api//submit",
    ]
    lengths: list[int | None] = [
        None,
        0,
        1,
        500_000,
        MAX_CONTENT_LENGTH - 1,
        MAX_CONTENT_LENGTH,
        MAX_CONTENT_LENGTH + 1,
        MAX_CONTENT_LENGTH * 2,
        10**12,
    ]
    cases = []
    for path in paths:
        for length in lengths:
            for language in LANGUAGES:
                headers = {"Accept-Language": language} if language else {}
                environ = {"CONTENT_LENGTH": str(length)} if length is not None else {}
                with APP.test_request_context(
                    path, method="POST", headers=headers, environ_overrides=environ
                ):
                    exc = RequestEntityTooLarge()
                    answer = request_too_large_response(exc)
                    if answer is exc:
                        out: dict[str, Any] = {"page": True}
                    else:
                        response = flask.make_response(answer)
                        out = {
                            "status": response.status_code,
                            "content_type": response.content_type,
                            "raw": response.get_data(as_text=True),
                        }
                cases.append(
                    {
                        "path": path,
                        "content_length": length,
                        "language": language,
                        "out": out,
                    }
                )
    return cases


def record_not_text(rng: random.Random) -> list[dict[str, Any]]:
    values: list[Any] = [
        None,
        "",
        "text",
        " ",
        0,
        1,
        -1,
        1.5,
        True,
        False,
        [],
        ["a"],
        {},
        {"a": 1},
        "\u00e9",
    ]
    names = ["title", "message", "bark_url", "feedback_text", "\u00e9", "a", "b"]
    cases = []
    for _ in range(300):
        picked = rng.sample(names, rng.randint(0, 5))
        given = {name: rng.choice(values) for name in picked}
        cases.append({"values": given, "out": fields_that_are_not_text(**given)})
    for value in values:
        given = {"only": value}
        cases.append({"values": given, "out": fields_that_are_not_text(**given)})
    cases.append({"values": {}, "out": fields_that_are_not_text()})
    return cases


def record_line_breaks(rng: random.Random) -> list[dict[str, Any]]:
    texts = [
        "",
        "\n",
        "\r",
        "\r\n",
        "\n\r",
        "\r\r\n",
        "\r\n\r\n",
        "\r\n\n",
        "\n\r\n",
        "a\r\nb",
        "a\rb",
        "a\nb",
        "one\r\ntwo\rthree\nfour",
        "\r\n\r\r\n\n\r",
        "a\u2028b\u2029c\x85d\x0be\x0cf",
        "  a\r\n  ",
        "\u00e9\r\n\u4e2d\r\U0001f600",
        "\r" * 5,
        "\r\n" * 5,
        *tricky_strings(71, 40, 20),
    ]
    pieces = ["a", "\r", "\n", "\r\n", " ", "\u2028", "\x85", "\u00e9"]
    for _ in range(300):
        texts.append("".join(rng.choice(pieces) for _ in range(rng.randint(0, 14))))
    return [{"text": text, "out": normalize_line_breaks(text)} for text in texts]


def record_invalid_value(rng: random.Random) -> list[dict[str, Any]]:
    field_lists = [
        [],
        ["a"],
        ["b", "a"],
        ["a", "a"],
        ["bark_url", "bark_device_key", "bark_url"],
        ["z", "\u00e9", "a", "\u4e2d", "A", "_", "\U0001f600", "\uffff"],
        ["a b", "a,b", "a, b"],
        [""],
        ["", "a"],
        ["<script>", "&amp;", '"quote"'],
        ["feedback_text"],
        *[
            [
                rng.choice(["x", "y", "z", "bark_url", "title", "\u00e9"])
                for _ in range(rng.randint(0, 6))
            ]
            for _ in range(60)
        ],
    ]
    cases = []
    for fields in field_lists:
        for language in LANGUAGES:
            headers = {"Accept-Language": language} if language else {}
            with APP.test_request_context("/api/x", method="POST", headers=headers):
                response = flask.make_response(invalid_value_response(list(fields)))
            cases.append(
                {
                    "fields": fields,
                    "language": language,
                    "out": {
                        "status": response.status_code,
                        "content_type": response.content_type,
                        "raw": response.get_data(as_text=True),
                    },
                }
            )
    return cases


def main() -> None:
    rng = random.Random(20260602)
    data = {
        "bodies": record_bodies(rng),
        "too_large": record_too_large(rng),
        "not_text": record_not_text(rng),
        "line_breaks": record_line_breaks(rng),
        "invalid_value": record_invalid_value(rng),
    }
    write_vectors("web_body", data)


if __name__ == "__main__":
    main()
