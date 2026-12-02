"""Record vectors for `web::uploads::extract`, `ParsedForm::holds_an_answer` and the limits, from
`web_ui_routes/_upload_helpers.py` and `web_ui_routes/_task_answer.py`.

A case is a request and the limits of the image reader. The request goes through Flask as in
`uploads_multipart.py`: the environ is built by hand, and Werkzeug reads the form. The oracle is
what a submit route does with it, in the order the routes do it:

1. `request.form` and `request.files`, which read the body. They may raise a `413` or a `400`.
2. `request_holds_an_answer()`.
3. `extract_uploaded_images(request, include_metadata=...)`.

The module constants `MAX_IMAGES_PER_REQUEST`, `MAX_TOTAL_UPLOAD_BYTES` and `MAX_FILE_SIZE_BYTES`
are set for each case, so that a limit can be tested with a few hundred bytes. `uuid` is replaced
by a counter, and the logger by a list. The log is recorded as `[level, reason, number]`: the Rust
side logs the same events with the same reasons, in English.

Every input is the same on every run: the generators use seeded `random.Random` objects.

Sets:

- `requests`: the cases above.
- `limits`: the constants, `is_image_field`, and the file name that `extract_uploaded_images`
  takes from a path.

An image is written as parts, so that a large file costs a few bytes: a string is base64 of
bytes, and `["fill", byte, count]` repeats one byte.
"""

from __future__ import annotations

import logging
import random
import re
import sys
import uuid
from collections import Counter
from collections.abc import Sequence
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _uploads_blob import Blob
from _uploads_images import (
    MIMES,
    NAMES,
    ODD_FILES,
    corruptions,
    png,
    small_images,
)
from _uploads_wsgi import (
    Piece,
    assemble,
    compact,
    environ,
    merge,
    multipart,
    part,
)
from _util import isolate_config, tricky_strings, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from flask import Flask, request  # noqa: E402
from werkzeug.exceptions import HTTPException  # noqa: E402

from ai_intervention_agent.web_ui_routes import _upload_helpers as helpers  # noqa: E402
from ai_intervention_agent.web_ui_routes._task_answer import (  # noqa: E402
    request_holds_an_answer,
)

APP = Flask("uploads_extract")
APP.config.update(
    MAX_CONTENT_LENGTH=100 * 1024 * 1024 + 1024 * 1024,
    MAX_FORM_MEMORY_SIZE=500_000,
    MAX_FORM_PARTS=1000,
)

REAL = {
    "max_images": helpers.MAX_IMAGES_PER_REQUEST,
    "max_total_bytes": helpers.MAX_TOTAL_UPLOAD_BYTES,
    "max_file_bytes": helpers.MAX_FILE_SIZE_BYTES,
}
OUTCOMES: Counter[str] = Counter()
LOGS: Counter[str] = Counter()


class Ids:
    """`uuid` as the module sees it: the n-th call gives the number n."""

    def __init__(self) -> None:
        self.count = 0

    def uuid4(self) -> uuid.UUID:
        self.count += 1
        return uuid.UUID(int=self.count)


class Log:
    """The logger of the module, as a list."""

    def __init__(self) -> None:
        self.records: list[tuple[str, str]] = []

    def debug(self, message: str, *args: Any, **kwargs: Any) -> None:
        self.records.append(("debug", message))

    def info(self, message: str, *args: Any, **kwargs: Any) -> None:
        self.records.append(("info", message))

    def warning(self, message: str, *args: Any, **kwargs: Any) -> None:
        self.records.append(("warning", message))

    def error(self, message: str, *args: Any, **kwargs: Any) -> None:
        self.records.append(("error", message))


def number_in(pattern: str, message: str) -> int:
    found = re.findall(pattern, message)
    assert found, message
    return int(found[-1])


def event_of(level: str, message: str) -> list[Any]:
    """`[level, reason, number]` for a message of the module."""
    if "达到单次请求图片数量上限" in message:
        event = [level, "count_cap", None]
    elif "达到单次请求累计字节上限" in message:
        reason = (
            "bytes_cap_exceeded" if "会超过上限" in message else "bytes_cap_reached"
        )
        event = [level, reason, None]
    elif "文件超过单文件上限" in message:
        event = [
            level,
            "file_too_large",
            number_in(r"已读 (\d+) bytes，拒绝$", message),
        ]
    elif "文件验证失败" in message:
        event = [level, "invalid_file", None]
    elif "文件验证警告" in message:
        event = [level, "file_warnings", None]
    elif "处理图片" in message:
        event = [level, "processed", number_in(r"\((\d+) bytes\) - 类型: ", message)]
    elif "个字段名不以" in message:
        event = [level, "ignored_fields", number_in(r"已忽略 (\d+) 个字段名", message)]
    else:
        raise AssertionError(message)
    LOGS[f"{event[0]} {event[1]}"] += 1
    return event


def shape(entry: dict[str, Any]) -> dict[str, Any]:
    """An image of the result, with its keys in order and the long base64 as a hash."""
    return {
        key: compact(value) if key == "data" else value for key, value in entry.items()
    }


def outcome(
    content_type: str | None,
    body: bytes,
    chunked: bool,
    length: int | None,
    caps: dict[str, int],
    metadata: bool,
) -> dict[str, Any]:
    helpers.MAX_IMAGES_PER_REQUEST = caps["max_images"]
    helpers.MAX_TOTAL_UPLOAD_BYTES = caps["max_total_bytes"]
    helpers.MAX_FILE_SIZE_BYTES = caps["max_file_bytes"]
    log = Log()
    helpers.__dict__.update(uuid=Ids(), logger=log)
    with APP.request_context(environ(content_type, body, chunked, length, None)):
        try:
            files = [[key, len(items)] for key, items in request.files.lists()]
            form = [
                [key, [compact(value) for value in values]]
                for key, values in request.form.lists()
            ]
        except HTTPException as exc:
            OUTCOMES[f"{exc.code} {type(exc).__name__}"] += 1
            return {"error": {"status": exc.code, "name": type(exc).__name__}}
        try:
            answer: Any = request_holds_an_answer()
        except Exception as exc:
            answer = {"exception": type(exc).__name__}
        try:
            images: Any = [
                shape(entry)
                for entry in helpers.extract_uploaded_images(
                    request, include_metadata=metadata
                )
            ]
        except Exception as exc:
            images = {"exception": type(exc).__name__}
    OUTCOMES["form"] += 1
    return {
        "form": form,
        "files": files,
        "answer": answer,
        "images": images,
        "logs": [event_of(level, message) for level, message in log.records],
    }


def case(
    note: str,
    content_type: str | None,
    pieces: Sequence[Piece],
    *,
    caps: dict[str, int] | None = None,
    metadata: bool = False,
    chunked: bool = False,
    length: int | str | None = "auto",
) -> dict[str, Any]:
    blob = Blob(*merge(pieces))
    data = blob.data()
    if chunked:
        declared = None
    elif length == "auto":
        declared = len(data)
    else:
        assert length is None or isinstance(length, int)
        declared = length
    settings = {**REAL, **(caps or {})}
    return {
        "note": note,
        "content_type": content_type,
        "body": blob.spec(),
        "chunked": chunked,
        "content_length": declared,
        "caps": settings,
        "metadata": metadata,
        "out": outcome(content_type, data, chunked, declared, settings, metadata),
    }


def form(
    note: str,
    parts: list[list[Piece]],
    *,
    caps: dict[str, int] | None = None,
    metadata: bool = False,
    chunked: bool = False,
    length: int | str | None = "auto",
) -> dict[str, Any]:
    return case(
        note,
        multipart(),
        assemble(parts),
        caps=caps,
        metadata=metadata,
        chunked=chunked,
        length=length,
    )


def upload(
    name: str | None,
    data: Piece | list[Piece],
    filename: str | None = "a.png",
    content_type: str | None = None,
) -> list[Piece]:
    return part(name, data, filename=filename, content_type=content_type)


BASE = png(1, 1)


def sized(total: int) -> list[Piece]:
    """A PNG of exactly `total` bytes: the real header, then zeros."""
    if total <= len(BASE):
        return [BASE[:total]]
    return [BASE, (0, total - len(BASE))]


def record_single() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for label, data, filename in small_images():
        for metadata in (False, True):
            cases.append(
                form(
                    f"{label}, metadata {metadata}",
                    [upload("image_0", data, filename)],
                    metadata=metadata,
                )
            )
    for mime in MIMES:
        for metadata in (False, True):
            cases.append(
                form(
                    f"png declared as {mime!r}, metadata {metadata}",
                    [upload("image_0", BASE, "a.png", mime)],
                    metadata=metadata,
                )
            )
    for name in NAMES:
        cases.append(form(f"png named {name!r}", [upload("image_0", BASE, name)]))
        cases.append(
            form(
                f"png named {name!r}, metadata",
                [upload("image_0", BASE, name)],
                metadata=True,
            )
        )
    return cases


def record_fields() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    names = [
        "image_0",
        "image_",
        "image_a",
        "image_\u00e9",
        "image_ 0",
        "image_0 ",
        " image_0",
        "Image_0",
        "IMAGE_0",
        "image",
        "images",
        "image-0",
        "image0",
        "xx_image_0",
        "file",
        "photo",
        "",
        "image_" + "x" * 100,
    ]
    for name in names:
        cases.append(form(f"png in field {name!r}", [upload(name, BASE)]))
        cases.append(
            form(
                f"png in field {name!r} and the answer fields",
                [
                    upload(name, BASE),
                    part("feedback_text", b"hello"),
                    part("selected_options", b"[]"),
                ],
            )
        )
    # The order of the images is the order of the first appearance of the field.
    cases.append(
        form(
            "images out of order with others between",
            [
                upload("image_2", BASE, "c.png"),
                part("feedback_text", b"x"),
                upload("other", BASE, "o.png"),
                upload("image_0", BASE, "a.png"),
                upload("image_1", BASE, "b.png"),
            ],
        )
    )
    # Only the first file of a field is read.
    first_bad = b"not an image"
    for label, parts in (
        (
            "two files in one field",
            [upload("image_0", BASE, "a.png"), upload("image_0", BASE, "b.png")],
        ),
        (
            "bad file then good file in one field",
            [upload("image_0", first_bad, "a.png"), upload("image_0", BASE, "b.png")],
        ),
        (
            "unnamed file then good file in one field",
            [upload("image_0", BASE, ""), upload("image_0", BASE, "b.png")],
        ),
        (
            "three files in one field and one in another",
            [
                upload("image_0", BASE, "a.png"),
                upload("image_0", BASE, "b.png"),
                upload("image_1", BASE, "c.png"),
                upload("image_0", BASE, "d.png"),
            ],
        ),
    ):
        for metadata in (False, True):
            cases.append(
                form(f"{label}, metadata {metadata}", parts, metadata=metadata)
            )
    # A part with a filename of nothing, and one with a blank name.
    for filename in ("", " ", "\t", "\u3000"):
        cases.append(
            form(f"filename {filename!r}", [upload("image_0", BASE, filename)])
        )
    # A part with no filename is a text field, whatever its name.
    cases.append(form("image field as text", [part("image_0", b"data")]))
    cases.append(
        form(
            "image field as text and as file",
            [part("image_0", b"data"), upload("image_0", BASE)],
        )
    )
    return cases


def record_answers() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    fields: list[tuple[str, list[list[Piece]]]] = [
        ("nothing", []),
        ("feedback_text", [part("feedback_text", b"")]),
        ("selected_options", [part("selected_options", b"[]")]),
        (
            "both",
            [part("feedback_text", b"a"), part("selected_options", b'["x"]')],
        ),
        ("another field", [part("task_id", b"1")]),
        ("upper case", [part("Feedback_Text", b"a")]),
        ("padded name", [part("feedback_text ", b"a")]),
        ("text in a file field", [upload("feedback_text", b"text", "t.txt")]),
        ("image field only", [upload("image_0", BASE)]),
        ("other file only", [upload("file", BASE)]),
        ("other file and text", [upload("file", BASE), part("feedback_text", b"")]),
        ("text field with no name", [part(None, b"v")]),
        (
            "text field with no name and an answer",
            [part(None, b"v"), part("feedback_text", b"")],
        ),
        ("empty name", [part("", b"v")]),
    ]
    for label, parts in fields:
        cases.append(form(f"answer: {label}", parts))
    # A file part with no name has the key `None` in `request.files`.
    for label, parts in (
        ("nameless file", [upload(None, BASE)]),
        ("nameless file then image", [upload(None, BASE), upload("image_0", BASE)]),
        ("image then nameless file", [upload("image_0", BASE), upload(None, BASE)]),
        (
            "other, nameless, image",
            [upload("file", BASE), upload(None, BASE), upload("image_0", BASE)],
        ),
        (
            "nameless file and the answer fields",
            [
                upload(None, BASE),
                part("feedback_text", b"x"),
                part("selected_options", b"[]"),
            ],
        ),
        ("two nameless files", [upload(None, BASE), upload(None, BASE, "b.png")]),
        ("nameless file without filename value", [upload(None, BASE, "")]),
    ):
        for metadata in (False, True):
            cases.append(
                form(f"{label}, metadata {metadata}", parts, metadata=metadata)
            )
    return cases


def record_limits() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []

    # The number of images.
    for limit in (1, 2, 3):
        for count in range(limit + 3):
            parts = [upload(f"image_{i}", BASE, f"{i}.png") for i in range(count)]
            cases.append(
                form(
                    f"{count} images, limit {limit}", parts, caps={"max_images": limit}
                )
            )
    for count in (9, 10, 11, 12, 25):
        parts = [upload(f"image_{i}", BASE, f"{i}.png") for i in range(count)]
        cases.append(form(f"{count} images, real limits", parts))
        cases.append(form(f"{count} images, metadata", parts, metadata=True))
    # Files that do not count: a bad file is not an image, so a later one still fits.
    cases.append(
        form(
            "bad files before the limit",
            [
                upload("image_0", b"bad", "a.png"),
                upload("image_1", b"", "b.png"),
                upload("image_2", BASE, "c.png"),
                upload("image_3", BASE, "d.png"),
                upload("image_4", BASE, "e.png"),
            ],
            caps={"max_images": 2},
        )
    )
    cases.append(
        form(
            "unnamed files before the limit",
            [
                upload("image_0", BASE, ""),
                upload("image_1", BASE, "b.png"),
                upload("image_2", BASE, "c.png"),
            ],
            caps={"max_images": 1},
        )
    )
    # The other fields do not count against the limit and are all named once.
    cases.append(
        form(
            "ignored fields and the count limit",
            [
                upload("a", BASE),
                upload("image_0", BASE, "a.png"),
                upload("b", BASE),
                upload("image_1", BASE, "b.png"),
                upload("c", BASE),
            ],
            caps={"max_images": 1},
        )
    )

    # The size of one file, read up to one byte past the limit.
    for limit in (100, 1000):
        for delta in (-2, -1, 0, 1, 2, 10 * limit):
            size = max(limit + delta, 0)
            cases.append(
                form(
                    f"file of {size} bytes, limit {limit}",
                    [upload("image_0", sized(size), "a.png")],
                    caps={"max_file_bytes": limit},
                )
            )
    cases.append(
        form(
            "a large file, then a small one",
            [
                upload("image_0", sized(5000), "a.png"),
                upload("image_1", sized(300), "b.png"),
            ],
            caps={"max_file_bytes": 1000},
        )
    )
    # A file of exactly 10 MiB, and one byte more, at the real limit.
    for size in (10 * 1024 * 1024 - 1, 10 * 1024 * 1024, 10 * 1024 * 1024 + 1):
        cases.append(
            form(
                f"file of {size} bytes, real limits",
                [upload("image_0", sized(size), "a.png")],
            )
        )

    # The sum of the files. A file that does not fit is dropped and the later ones are tried.
    base = len(BASE)
    for total in (500, 1000):
        for sizes in (
            [base, base, base],
            [total, base],
            [total // 2, total // 2, base],
            [total // 2, total // 2 + 1, base],
            [total - 1, 1, base, base],
            [total + 1, base],
            [total // 2, total, total // 4, base],
            [total // 2, total, base, total // 4, base],
            [total, total, total],
        ):
            parts = [
                upload(f"image_{i}", sized(n), f"{i}.png") for i, n in enumerate(sizes)
            ]
            cases.append(
                form(
                    f"sizes {sizes}, total limit {total}",
                    parts,
                    caps={"max_total_bytes": total, "max_file_bytes": 10_000},
                )
            )
    cases.append(
        form(
            "total limit reached, then an ignored field and a bad file",
            [
                upload("image_0", sized(100), "a.png"),
                upload("other", BASE, "o.png"),
                upload("image_1", b"bad", "b.png"),
                upload("image_2", sized(50), "c.png"),
            ],
            caps={"max_total_bytes": 100},
        )
    )
    # Both limits at once.
    cases.append(
        form(
            "both limits",
            [upload(f"image_{i}", sized(300), f"{i}.png") for i in range(8)],
            caps={"max_images": 3, "max_total_bytes": 1000, "max_file_bytes": 400},
        )
    )
    return cases


def record_ignored() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for count in (1, 2, 5, 6, 7, 12):
        parts = [upload(f"other_{i}", BASE, f"{i}.png") for i in range(count)]
        cases.append(form(f"{count} ignored files", parts))
        cases.append(
            form(
                f"{count} ignored files and an image",
                [*parts, upload("image_0", BASE, "a.png")],
            )
        )
    cases.append(
        form(
            "ignored name of 100 characters",
            [upload("x" * 100, BASE), upload("\u4e2d" * 50, BASE)],
        )
    )
    cases.append(
        form(
            "the same ignored name twice",
            [upload("other", BASE), upload("other", BASE, "b.png")],
        )
    )
    cases.append(
        form(
            "ignored files with no filename and a text field",
            [part("other", b"text"), upload("images", BASE)],
        )
    )
    return cases


def record_invalid() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for label, data in ODD_FILES:
        cases.append(form(f"odd file {label}", [upload("image_0", data, "a.png")]))
    rng = random.Random(1301)
    for label, data, filename in small_images()[:6]:
        for note, damaged in corruptions(rng, data)[:60]:
            cases.append(
                form(
                    f"{label}, {note}",
                    [upload("image_0", damaged, filename)],
                    metadata=rng.random() < 0.3,
                )
            )
    scripts = [
        b"<?php echo 1; ?>",
        b"<script>alert(1)</script>",
        b"GIF89a<script>alert(1)</script>",
        BASE + b"<?php system($_GET['c']); ?>",
    ]
    for script in scripts:
        cases.append(form("script payload", [upload("image_0", script, "a.png")]))
    # Dangerous names and names with a path.
    for filename in (
        "a.exe",
        "a.png.exe",
        "dir/a.png",
        "..\\a.png",
        "C:\\a.png",
        "a.png\x00",
        ".",
    ):
        cases.append(form(f"name {filename!r}", [upload("image_0", BASE, filename)]))
    return cases


def record_requests() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    ct = multipart()
    one = assemble([upload("image_0", BASE, "a.png"), part("feedback_text", b"hi")])
    for label, content_type, pieces in (
        ("json", "application/json", [b'{"feedback_text": "x"}']),
        ("json with charset", "application/json; charset=utf-8", [b"{}"]),
        ("plain text", "text/plain", [b"feedback_text=x"]),
        ("no content type", None, [b"feedback_text=x"]),
        ("empty content type", "", [b"feedback_text=x"]),
        (
            "urlencoded",
            "application/x-www-form-urlencoded",
            [b"feedback_text=x&selected_options=%5B%5D"],
        ),
        ("urlencoded, no answer", "application/x-www-form-urlencoded", [b"task_id=1"]),
        ("multipart without boundary", "multipart/form-data", one),
        ("multipart with an empty boundary", "multipart/form-data; boundary=", one),
        ("multipart with another boundary", "multipart/form-data; boundary=zz", one),
        ("multipart in upper case", "MULTIPART/FORM-DATA; boundary=b", one),
        ("multipart with spaces", "multipart/form-data ; boundary=b", one),
        ("multipart with a quoted boundary", 'multipart/form-data; boundary="b"', one),
        ("a multipart type that is not a form", "multipart/mixed; boundary=b", one),
    ):
        cases.append(case(f"request: {label}", content_type, pieces))
    body = one
    cases.append(case("request: chunked", ct, body, chunked=True))
    # A request with neither a length nor chunks has no body on the wire.
    cases.append(case("request: no length and no body", ct, [], length=None))
    cases.append(case("request: declared length too small", ct, body, length=40))
    cases.append(case("request: declared length too large", ct, body, length=100_000))
    cases.append(
        case("request: declared length over the maximum", ct, body, length=106_000_000)
    )
    cases.append(
        case(
            "request: declared length at the maximum",
            ct,
            body,
            length=100 * 1024 * 1024 + 1024 * 1024,
        )
    )
    cases.append(
        case(
            "request: body cut before the end",
            ct,
            [assemble([upload("image_0", BASE, "a.png")])[0]],
        )
    )
    # A file too large for the form reader to give whole.
    cases.append(
        form(
            "a text field over the limit",
            [part("feedback_text", [(ord("x"), 500_001)]), upload("image_0", BASE)],
        )
    )
    cases.append(
        form(
            "a text field at the limit and an image",
            [part("feedback_text", [(ord("x"), 500_000)]), upload("image_0", BASE)],
        )
    )
    cases.append(
        form(
            "a long text field and an image, chunked",
            [part("feedback_text", [(ord("y"), 300_000)]), upload("image_0", BASE)],
            chunked=True,
        )
    )
    cases.append(
        form(
            "1001 parts",
            [part(f"f{i}", b"v") for i in range(1001)],
        )
    )
    return cases


def record_random() -> list[dict[str, Any]]:
    rng = random.Random(2711)
    images = small_images()
    names = [
        *[f"image_{i}" for i in range(13)],
        "image_",
        "images",
        "file",
        "Image_0",
        "photo",
        "image_\u00e9",
    ]
    texts = ["feedback_text", "selected_options", "task_id", "auto_resubmit", "note"]
    filenames = [
        "a.png",
        "b.JPG",
        "c d.gif",
        "\u56fe.webp",
        "x.bmp",
        "",
        " ",
        ".png",
        "a/b.png",
        "d.exe",
        "e",
    ]
    cap_sets: list[dict[str, int]] = [
        {},
        {},
        {"max_images": 1},
        {"max_images": 3},
        {"max_total_bytes": 400},
        {"max_total_bytes": 3000},
        {"max_file_bytes": 150},
        {"max_file_bytes": 1000},
        {"max_images": 3, "max_total_bytes": 1500, "max_file_bytes": 600},
        {"max_images": 2, "max_total_bytes": 700, "max_file_bytes": 400},
    ]
    cases: list[dict[str, Any]] = []
    for _ in range(700):
        parts: list[list[Piece]] = []
        for _ in range(rng.randint(0, 14)):
            roll = rng.random()
            name = rng.choice(names)
            if roll < 0.42:
                _, data, filename = rng.choice(images)
                parts.append(
                    upload(name, data, rng.choice([filename, filename, *filenames]))
                )
            elif roll < 0.55:
                _, data, filename = rng.choice(images)
                _, damaged = rng.choice(corruptions(rng, data))
                parts.append(upload(name, [damaged], filename))
            elif roll < 0.62:
                parts.append(upload(name, sized(rng.randint(0, 1500)), "s.png"))
            elif roll < 0.70:
                parts.append(
                    upload(name, BASE, rng.choice(filenames), rng.choice(MIMES))
                )
            elif roll < 0.75:
                parts.append(upload(None, BASE, rng.choice(filenames)))
            else:
                parts.append(
                    part(
                        rng.choice(texts),
                        rng.choice([b"", b"x", b"[]", "\u00e9".encode()]),
                    )
                )
        cases.append(
            form(
                "random",
                parts,
                caps=rng.choice(cap_sets),
                metadata=rng.random() < 0.5,
                chunked=rng.random() < 0.15,
            )
        )
    return cases


def record_limit_values() -> dict[str, Any]:
    prefixes = [
        "image_",
        "image_0",
        "image_\u00e9",
        "Image_0",
        "IMAGE_0",
        "image",
        "image-",
        "images",
        "mage_",
        "_image_",
        " image_0",
        "",
        "\u0131mage_0",
        "image_\x00",
        "xx_image_0",
    ]
    names = [*prefixes, *tricky_strings(7, 80, 12)]
    parts = ["", ".", "..", "a", "b.png", "x y", "..a", "a.", ".a"]
    rng = random.Random(33)
    paths = [
        *NAMES,
        *tricky_strings(11, 300, 14),
        *[
            rng.choice(["/", "\\", "//", "///", "\\\\", "/\\"]).join(
                rng.choice(parts) for _ in range(rng.randint(0, 5))
            )
            for _ in range(700)
        ],
    ]
    return {
        "constants": {
            "IMAGE_FIELD_PREFIX": helpers.IMAGE_FIELD_PREFIX,
            "MAX_IMAGES_PER_REQUEST": REAL["max_images"],
            "MAX_TOTAL_UPLOAD_BYTES": REAL["max_total_bytes"],
            "MAX_FILE_SIZE_BYTES": REAL["max_file_bytes"],
        },
        "is_image_field": [
            {"in": name, "out": helpers.is_image_field(name)} for name in names
        ],
        "path_names": [
            {"in": path, "out": Path(path.replace("\\", "/")).name} for path in paths
        ],
    }


def main() -> None:
    limits = record_limit_values()
    requests = (
        record_single()
        + record_fields()
        + record_answers()
        + record_limits()
        + record_ignored()
        + record_invalid()
        + record_requests()
        + record_random()
    )
    print(f"requests: {len(requests)} cases", file=sys.stderr)
    print(dict(sorted(OUTCOMES.items())), file=sys.stderr)
    print(dict(sorted(LOGS.items())), file=sys.stderr)
    write_vectors("uploads_extract", {"requests": requests, "limits": limits})


if __name__ == "__main__":
    main()
