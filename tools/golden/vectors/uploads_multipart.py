"""Record vectors for `web::uploads::reader` and the multipart reader below it, from Flask 3.1 and
Werkzeug 3.1.9.

Each case is a request: a content type, a body, how the length is given, and the three limits of
the app. The oracle is `request.form` and `request.files` of a Flask request. The WSGI environ is
built by hand, the way the development server of Werkzeug builds it: a request with a
`Content-Length` has no `wsgi.input_terminated`, so its body is limited to that length and a body
that ends sooner is a client that went away. A chunked request has `wsgi.input_terminated`, so its
body is limited to `MAX_CONTENT_LENGTH`. The test client of Werkzeug would set it for both, and the
Web UI is not served that way.

A case has `out`: the form as `[name, [values]]` in the order of first appearance, the files as
`[name, [{filename, content_type, size, sha256}]]`, and `heads`, the SHA-256 of the first
`HEAD` bytes of the first file of each name. Or it has `error`: the status and the class of the
HTTP error that Werkzeug raised.

Every input is the same on every run: the generators use seeded `random.Random` objects.

Sets:

- `forms`: well-formed and odd multipart and urlencoded requests, header variants, charsets,
  limits of the three kinds, and lengths that do not match the body.
- `sweeps`: bodies cut at every length, bodies with random changes, random sequences of
  delimiters and headers, and files whose size puts a boundary on the edge of a 64 KiB read.

A body is written as parts, so that a file of a megabyte costs a few bytes: a string is base64 of
bytes, and `["fill", byte, count]` repeats one byte.
"""

from __future__ import annotations

import hashlib
import io
import random
import sys
from collections import Counter
from collections.abc import Sequence
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _uploads_blob import Blob
from _util import write_vectors
from flask import Flask, request
from werkzeug.exceptions import HTTPException

Piece = bytes | tuple[int, int]

CRLF = b"\r\n"
LF = b"\n"
CR = b"\r"

DEFAULTS = {
    "max_content_length": 100 * 1024 * 1024 + 1024 * 1024,
    "max_form_memory_size": 500_000,
    "max_form_parts": 1000,
}
HEAD = 1000
CHUNK = 64 * 1024

APP = Flask("uploads_multipart")
OUTCOMES: Counter[str] = Counter()


class Resetting(io.RawIOBase):
    """A body that a reset ends after `after` bytes.

    A read that would pass that point fails and gives nothing, as `BufferedReader` over a socket
    does: the bytes it had read for that call are lost.
    """

    def __init__(self, body: bytes, after: int) -> None:
        self.data = body[:after]
        self.at = 0

    def readable(self) -> bool:
        return True

    def readinto(self, buffer: Any) -> int:
        size = len(buffer)
        if self.at + size > len(self.data):
            raise OSError("connection reset")
        buffer[:size] = self.data[self.at : self.at + size]
        self.at += size
        return size


def environ(
    content_type: str | None,
    body: bytes,
    chunked: bool,
    length: int | None,
    resets_after: int | None,
) -> dict[str, Any]:
    env: dict[str, Any] = {
        "REQUEST_METHOD": "POST",
        "SCRIPT_NAME": "",
        "PATH_INFO": "/api/submit",
        "QUERY_STRING": "",
        "SERVER_NAME": "127.0.0.1",
        "SERVER_PORT": "8080",
        "SERVER_PROTOCOL": "HTTP/1.1",
        "HTTP_HOST": "127.0.0.1:8080",
        "wsgi.version": (1, 0),
        "wsgi.url_scheme": "http",
        "wsgi.input": (
            io.BufferedReader(io.BytesIO(body))
            if resets_after is None
            else Resetting(body, resets_after)
        ),
        "wsgi.errors": io.StringIO(),
        "wsgi.multithread": True,
        "wsgi.multiprocess": False,
        "wsgi.run_once": False,
    }
    if content_type is not None:
        env["CONTENT_TYPE"] = content_type
    if chunked:
        env["HTTP_TRANSFER_ENCODING"] = "chunked"
        env["wsgi.input_terminated"] = True
    elif length is not None:
        env["CONTENT_LENGTH"] = str(length)
    return env


def text(value: str) -> Any:
    """A text value as it is, or its length and SHA-256 when it is long."""
    if len(value) <= 1000:
        return value
    return ["long", len(value), hashlib.sha256(value.encode("utf-8")).hexdigest()]


def dump(form: Any, files: Any) -> dict[str, Any]:
    file_entries = []
    heads = []
    for key, items in files.lists():
        entries = []
        for index, item in enumerate(items):
            data = item.read()
            entries.append(
                {
                    "filename": item.filename,
                    "content_type": item.content_type,
                    "size": len(data),
                    "sha256": hashlib.sha256(data).hexdigest(),
                }
            )
            if index == 0:
                heads.append([key, hashlib.sha256(data[:HEAD]).hexdigest()])
        file_entries.append([key, entries])
    return {
        "form": [
            [key, [text(value) for value in values]] for key, values in form.lists()
        ],
        "files": file_entries,
        "heads": heads,
    }


def outcome(
    content_type: str | None,
    body: bytes,
    chunked: bool,
    length: int | None,
    limits: dict[str, int],
    resets_after: int | None,
) -> dict[str, Any]:
    APP.config.update(
        MAX_CONTENT_LENGTH=limits["max_content_length"],
        MAX_FORM_MEMORY_SIZE=limits["max_form_memory_size"],
        MAX_FORM_PARTS=limits["max_form_parts"],
    )
    with APP.request_context(
        environ(content_type, body, chunked, length, resets_after)
    ):
        try:
            result = dump(request.form, request.files)
        except HTTPException as exc:
            OUTCOMES[f"{exc.code} {type(exc).__name__}"] += 1
            return {"error": {"status": exc.code, "name": type(exc).__name__}}
        except Exception as exc:
            OUTCOMES[f"exception {type(exc).__name__}"] += 1
            return {"error": {"exception": type(exc).__name__}}
    OUTCOMES["form" if result["form"] or result["files"] else "empty"] += 1
    return result


def merge(pieces: Sequence[Piece]) -> list[Piece]:
    out: list[Piece] = []
    for piece in pieces:
        if isinstance(piece, tuple):
            if piece[1]:
                out.append(piece)
        elif piece:
            if out and isinstance(out[-1], bytes):
                out[-1] += piece
            else:
                out.append(piece)
    return out


def case(
    note: str,
    content_type: str | None,
    pieces: Sequence[Piece],
    *,
    chunked: bool = False,
    length: int | str | None = "auto",
    limits: dict[str, int] | None = None,
    resets_after: int | None = None,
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
    settings = {**DEFAULTS, **(limits or {})}
    return {
        "note": note,
        "content_type": content_type,
        "body": blob.spec(),
        "chunked": chunked,
        "content_length": declared,
        "limits": settings,
        "resets_after": resets_after,
        "out": outcome(content_type, data, chunked, declared, settings, resets_after),
    }


def part(
    name: str | None,
    value: Piece | list[Piece] = b"",
    *,
    filename: str | None = None,
    content_type: str | None = None,
    extra: bytes | list[Piece] = b"",
    disposition: str | None = None,
    nl: bytes = CRLF,
) -> list[Piece]:
    if disposition is None:
        disposition = "form-data"
        if name is not None:
            disposition += f'; name="{name}"'
        if filename is not None:
            disposition += f'; filename="{filename}"'
    head = b"Content-Disposition: " + disposition.encode() + nl
    if content_type is not None:
        head += b"Content-Type: " + content_type.encode() + nl
    values = value if isinstance(value, list) else [value]
    extras = extra if isinstance(extra, list) else [extra]
    return [head, *extras, nl, *values]


def assemble(
    parts: list[list[Piece]],
    boundary: str = "b",
    *,
    nl: bytes = CRLF,
    preamble: bytes | list[Piece] = b"",
    epilogue: bytes | list[Piece] = b"",
    lead: bool = True,
    close: bool = True,
    final_nl: bool = True,
) -> list[Piece]:
    mark = b"--" + boundary.encode()
    pieces: list[Piece] = [*(preamble if isinstance(preamble, list) else [preamble])]
    for index, body in enumerate(parts):
        pieces.append((nl if index > 0 or lead else b"") + mark + nl)
        pieces += body
    if close:
        pieces.append(nl + mark + b"--" + (nl if final_nl else b""))
    pieces += epilogue if isinstance(epilogue, list) else [epilogue]
    return pieces


def multipart(boundary: str = "b") -> str:
    return f"multipart/form-data; boundary={boundary}"


URLENCODED = "application/x-www-form-urlencoded"


def body_length(pieces: Sequence[Piece]) -> int:
    return len(Blob(*merge(pieces)).data())


def shapes(nl: bytes) -> dict[str, list[list[Piece]]]:
    """Forms of every kind that the Web UI and its clients send, written with one line break."""

    def p(
        name: str | None,
        value: Piece | list[Piece] = b"",
        *,
        filename: str | None = None,
        content_type: str | None = None,
    ) -> list[Piece]:
        return part(name, value, filename=filename, content_type=content_type, nl=nl)

    png = b"\x89PNG\r\n\x1a\n" + bytes(range(40))
    return {
        "no parts": [],
        "one field": [p("a", b"1")],
        "one empty field": [p("a", b"")],
        "two fields": [p("a", b"1"), p("b", b"2")],
        "same name twice": [p("a", b"1"), p("a", b"2"), p("b", b"3")],
        "file and field": [p("a", b"1"), p("f", b"data", filename="x.txt")],
        "file with empty name": [p("f", b"data", filename="")],
        "file with no content": [p("f", b"", filename="x.txt")],
        "files under one name": [
            p("image_0", b"one", filename="1.png"),
            p("image_0", b"two", filename="2.png"),
        ],
        "nameless field": [p(None, b"v")],
        "nameless file": [p(None, b"v", filename="x")],
        "empty name": [p("", b"v")],
        "empty name file": [p("", b"v", filename="f")],
        "unicode names": [p("名字", "值".encode()), p("f", b"x", filename="文件.png")],
        "value with line breaks": [p("a", b"1\r\n2\n3\r4")],
        "value with dashes": [p("a", b"--b not a boundary --b-- nor this")],
        "value with near boundary": [p("a", b"x\r\n--bx more"), p("c", b"y")],
        "value with boundary and blank": [p("a", b"x\r\n--b   \r\ny")],
        "value that ends in cr": [p("a", b"x\r"), p("c", b"y")],
        "binary file": [p("f", bytes(range(256)) * 3, filename="all.bin")],
        "file with content type": [
            p("f", b"data", filename="a.png", content_type="image/png"),
            p("g", b"data", filename="a.png", content_type=""),
            p("h", b"data", filename="a.png", content_type="IMAGE/PNG; x=y"),
        ],
        "sample": [
            p("text", b"hello world"),
            p("empty", b""),
            p("text", b"second value"),
            p("image_0", png, filename="a.png", content_type="image/png"),
            p("image_0", b"another", filename="b.png", content_type="image/png"),
            p("note", "é中😀".encode(), content_type="text/plain; charset=utf-8"),
        ],
    }


def record_basic() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    ct = multipart()

    # Shapes of forms, with each line break style.
    for nl_name, nl in (("crlf", CRLF), ("lf", LF), ("cr", CR)):
        for label, parts in shapes(nl).items():
            cases.append(case(f"{label}, {nl_name}", ct, assemble(parts, nl=nl)))
    for label, parts in shapes(CRLF).items():
        cases.append(case(f"{label}, chunked", ct, assemble(parts), chunked=True))

    # Framing of the whole body.
    two = [part("a", b"1"), part("b", b"2")]
    framing: dict[str, dict[str, Any]] = {
        "preamble": {"preamble": b"This is the preamble."},
        "preamble with dashes": {"preamble": b"--not the boundary\r\n"},
        "preamble ending in a line break": {"preamble": b"text\r\n"},
        "no line break before the first boundary": {"lead": False},
        "no line break before the first boundary, with preamble": {
            "lead": False,
            "preamble": b"x",
        },
        "epilogue": {"epilogue": b"trailing text\r\n"},
        "epilogue of dashes": {"epilogue": b"--b\r\n--b--"},
        "no final line break": {"final_nl": False},
        "not closed": {"close": False},
        "not closed, with epilogue": {"close": False, "epilogue": b"more"},
        "lone cr at the end": {"final_nl": False, "epilogue": b"\r"},
    }
    for label, options in framing.items():
        cases.append(case(label, ct, assemble(two, **options)))
        cases.append(
            case(label + ", chunked", ct, assemble(two, **options), chunked=True)
        )

    # The boundary: how it is written in the header and what the body uses.
    boundaries = [
        ("b", "b"),
        (
            "----WebKitFormBoundary7MA4YWxkTrZu0gW",
            "----WebKitFormBoundary7MA4YWxkTrZu0gW",
        ),
        ("x" * 70, "x" * 70),
        ("x" * 200, "x" * 200),
        ('"a b"', "a b"),
        ('"a;b"', "a;b"),
        ('"a\\"b"', 'a"b'),
        ('"a\\\\b"', "a\\b"),
        ('"a%22b"', 'a"b'),
        ('"a"', "a"),
        ("a.b+c", "a.b+c"),
        ("a$b^c|d~e", "a$b^c|d~e"),
        ("a*b'c", "a*b'c"),
        ('"a.b+c(d)[e]{f}"', "a.b+c(d)[e]{f}"),
        ('"a?b\\"c"', 'a?b"c'),
        ("a=b", "a=b"),
        ("a b", "a b"),
        ("a(b)", "a(b)"),
        ("é", "é"),
        ('"é"', "é"),
        ('"é"', "e"),
        ("B", "b"),
        ("b", "B"),
        ("a;b", "a"),
        ("", "b"),
        ('""', "b"),
        ("x" * 3000, "x" * 3000),
    ]
    for header, used in boundaries:
        pieces = assemble(two, used, epilogue=b"e")
        cases.append(case(f"boundary {header[:30]!r}", multipart(header), pieces))

    # The content type.
    pieces = assemble(two)
    content_types: list[tuple[str, str | None]] = [
        ("none", None),
        ("empty", ""),
        ("blank", " "),
        ("tab", "\t"),
        ("upper", "MULTIPART/FORM-DATA; boundary=b"),
        ("mixed", "Multipart/Form-Data; Boundary=b"),
        ("spaced", " multipart/form-data ; boundary=b "),
        ("no space", "multipart/form-data;boundary=b"),
        ("two semicolons", "multipart/form-data;;boundary=b"),
        ("no boundary", "multipart/form-data"),
        ("no boundary, parameter", "multipart/form-data; charset=utf-8"),
        ("empty boundary", "multipart/form-data; boundary="),
        ("boundary first", "multipart/form-data; x=y; boundary=b; z=w"),
        ("two boundaries", "multipart/form-data; boundary=b; boundary=c"),
        ("two boundaries, other first", "multipart/form-data; boundary=c; boundary=b"),
        ("mixed type", "multipart/mixed; boundary=b"),
        ("related", "multipart/related; boundary=b"),
        ("text", "text/plain; boundary=b"),
        ("json", "application/json"),
        ("json with boundary", "application/json; boundary=b"),
        ("form type alias", "application/x-url-encoded"),
        ("octet stream", "application/octet-stream"),
        ("type only", "multipart/form-data;"),
        ("continuation boundary", "multipart/form-data; boundary*0=b"),
        ("charset boundary", "multipart/form-data; boundary*=utf-8''b"),
        ("charset boundary, percent", "multipart/form-data; boundary*=utf-8''%62"),
    ]
    for label, content_type in content_types:
        cases.append(case(f"content type: {label}", content_type, pieces))
        cases.append(
            case(f"content type: {label}, chunked", content_type, pieces, chunked=True)
        )

    # No length and not chunked: the server reads no body.
    cases.append(case("no length, no body", ct, [], length=None))
    cases.append(case("no length, no body, urlencoded", URLENCODED, [], length=None))
    cases.append(case("no length, no content type", None, [], length=None))
    cases.append(case("empty body", ct, []))
    cases.append(case("empty body, chunked", ct, [], chunked=True))
    cases.append(case("empty body, urlencoded", URLENCODED, []))
    cases.append(case("empty body, urlencoded, chunked", URLENCODED, [], chunked=True))
    return cases


def record_headers() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    ct = multipart()

    dispositions = [
        'form-data; name="a"',
        'form-data; name="a"; filename="b.txt"',
        'form-data; name="a"; filename=""',
        'form-data; name="a"; filename=',
        "form-data; name=a",
        "form-data; name=a; filename=b",
        "form-data",
        "form-data;",
        "form-data; filename=b",
        'form-data; filename="b"',
        "attachment; name=a",
        "inline",
        "",
        'name="a"',
        'form-data; name="a"; name="b"',
        'form-data; NAME="a"; FILENAME="b"',
        'form-data; name="a\\"b"',
        'form-data; name="a%22b"',
        'form-data; name="a\\\\b"',
        'form-data; name="a\\nb"',
        'form-data; name="a;b"',
        'form-data; name="a=b"',
        'form-data; name="unterminated',
        'form-data; name="a"; filename="unterminated',
        'form-data; name="中"; filename="文.png"',
        "form-data; name*=utf-8''%e4%b8%ad",
        "form-data; name*=iso-8859-1''%e9",
        "form-data; name*=latin-1''%e9",
        "form-data; name*0=a; name*1=b",
        "form-data; name*1=b; name*0=a",
        "form-data; name*0*=utf-8''%e4%b8; name*1*=%ad",
        "form-data; name=\"a\"; filename*=utf-8''%e4%b8%ad.png",
        'form-data; name="a"; filename="b.png"; filename*=utf-8\'\'c.png',
        'form-data; name="a"; filename*=utf-8\'\'c.png; filename="b.png"',
        'form-data; name="a"; filename="C:\\\\dir\\\\f.png"',
        'form-data; name="a"; filename="../../etc/passwd"',
        'form-data; name="a"; filename="a/b/c.png"',
        'form-data; name="a"; filename=" a.png "',
        'form-data; name = "a"',
        'form-data; name="a" ; filename="b"',
        'form-data;name="a";filename="b"',
        'form-data;\tname="a";\tfilename="b"',
        'form-data; name="a"; ; filename="b"',
        'form-data; name="a"; x; filename="b"',
        'form-data; name="a"; x=; filename="b"',
        "form-data; name=" + "a" * 300,
        'form-data; name="' + "é" * 200 + '"',
    ]
    for text in dispositions:
        for label, filename_value in (("field", b"value"), ("file", b"\x89PNG data")):
            cases.append(
                case(
                    f"disposition {text[:40]!r}, {label}",
                    ct,
                    assemble([part(None, filename_value, disposition=text)]),
                )
            )

    # Header lines: names, spacing, continuations, duplicates, bytes that are not UTF-8.
    def raw(head: bytes, value: bytes = b"v") -> list[dict[str, Any]]:
        return [case(f"raw head {head[:50]!r}", ct, assemble([[head, value]]))]

    heads = [
        b'Content-Disposition: form-data; name="a"\r\n\r\n',
        b'content-disposition: form-data; name="a"\r\n\r\n',
        b'CONTENT-DISPOSITION: form-data; name="a"\r\n\r\n',
        b'Content-Disposition:form-data; name="a"\r\n\r\n',
        b'Content-Disposition :form-data; name="a"\r\n\r\n',
        b'Content-Disposition:\tform-data; name="a"\r\n\r\n',
        b'  Content-Disposition: form-data; name="a"\r\n\r\n',
        b'\tContent-Disposition: form-data; name="a"\r\n\r\n',
        b'Content-Disposition: form-data; name="a"   \r\n\r\n',
        b'Content-Disposition: form-data;\r\n name="a"\r\n\r\n',
        b'Content-Disposition: form-data;\r\n\tname="a"\r\n\r\n',
        b"Content-Disposition: form-data;\r\n\r\n",
        b'Content-Disposition: form-data;\n name="a"\n\n',
        b'Content-Disposition: form-data;\r name="a"\r\r',
        b'Content-Disposition: form-data; name="a"\r\nX-Extra: 1\r\n\r\n',
        b'X-Extra: 1\r\nContent-Disposition: form-data; name="a"\r\n\r\n',
        b"X-Extra: 1\r\n\r\n",
        b'X-Extra\r\nContent-Disposition: form-data; name="a"\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\nContent-Disposition: form-data; name="b"\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\nContent-Type: text/plain\r\nContent-Type: image/png\r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="f"\r\nContent-Type: text/plain\r\nContent-Type: image/png\r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="f"\r\nContent-Type:\r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="f"\r\nContent-Type: \r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="f"\r\nContent-Type: image/png\r\n continued\r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="f"\r\ncontent-length: 5\r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="f"\r\nContent-Transfer-Encoding: base64\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\xff\r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="\xff.png"\r\n\r\n',
        b'Content-Disposition: form-data; name="a"; filename="\xc3\xa9.png"\r\n\r\n',
        b'X-Bad: \xc3\x28\r\nContent-Disposition: form-data; name="a"\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\nX-Nul: \x00\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\nX\x0bY: z\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\x0c\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\n\x0b\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\n \r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\n\t\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\n\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\n\n\r\n',
        b'Content-Disposition: form-data; name="a"\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\r\n',
        b'Content-Disposition: form-data; name="a"\n\n',
        b'Content-Disposition: form-data; name="a"\r\n\n',
        b'Content-Disposition: form-data; name="a"\r\r\r',
        b"\r\n",
        b"\n",
        b"\r\n\r\n",
        b': x\r\nContent-Disposition: form-data; name="a"\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\n:\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\nA:B:C\r\n\r\n',
        b'Content-Disposition: form-data; name="a"\r\n: \r\n\r\n',
    ]
    for head in heads:
        cases.extend(raw(head))
        cases.append(
            case(
                f"raw head {head[:50]!r}, lf",
                ct,
                assemble([[head.replace(CRLF, LF), b"v"]], nl=LF),
            )
        )

    # The charset of a text field.
    charsets = [
        None,
        "text/plain",
        "text/plain; charset=utf-8",
        "text/plain; charset=UTF-8",
        'text/plain; charset="utf-8"',
        "text/plain; charset=iso-8859-1",
        "text/plain; charset=ISO-8859-1",
        "text/plain; charset=ascii",
        "text/plain; charset=us-ascii",
        "text/plain; charset=US-ASCII",
        "text/plain; charset=latin-1",
        "text/plain; charset=latin1",
        "text/plain; charset=utf-16",
        "text/plain; charset=windows-1252",
        "text/plain; charset=",
        "text/plain; charset=utf-8; charset=iso-8859-1",
        "text/plain; charset=iso-8859-1; charset=utf-8",
        "text/plain; CHARSET=ISO-8859-1",
        "text/plain; charset*=iso-8859-1''iso-8859-1",
        "text/plain;charset=iso-8859-1",
        "charset=iso-8859-1",
        "",
        "iso-8859-1",
    ]
    values = [
        b"abc",
        "é中😀".encode(),
        b"\xe9",
        b"\xff\xfe\xfd",
        b"\xc3\x28",
        b"\xf0\x9f\x98",
        b"a\x80b",
        b"\xed\xa0\x80",
        b"\xc0\x80",
        b"\xf4\x90\x80\x80",
        b"\xe2\x82",
        b"\xe2\x82\xac\xe2",
    ]
    for content_type in charsets:
        for value in values:
            cases.append(
                case(
                    f"charset {content_type!r}, value {value!r}",
                    ct,
                    assemble([part("f", value, content_type=content_type)]),
                )
            )
    return cases


def record_limits() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    ct = multipart()
    fill = ord("x")

    # The number of parts.
    for limit, counts in ((1, (1, 2)), (3, (2, 3, 4)), (0, (0, 1))):
        for count in counts:
            parts = [part(f"f{i}", b"v") for i in range(count)]
            cases.append(
                case(
                    f"{count} parts, limit {limit}",
                    ct,
                    assemble(parts),
                    limits={"max_form_parts": limit},
                )
            )
    for count in (999, 1000, 1001):
        parts = [part(f"f{i}", b"v") for i in range(count)]
        cases.append(case(f"{count} parts", ct, assemble(parts)))

    # A text field: its size against `max_form_memory_size`, over several reads.
    for limit in (100_000, 500_000):
        for size in (limit - 1, limit, limit + 1):
            cases.append(
                case(
                    f"text field of {size}, limit {limit}",
                    ct,
                    assemble([part("t", [(fill, size)])]),
                    limits={"max_form_memory_size": limit},
                )
            )
    cases.append(
        case(
            "two text fields at the limit",
            ct,
            assemble([part("t", [(fill, 400_000)]), part("u", [(fill, 400_000)])]),
        )
    )
    cases.append(
        case(
            "text field of 300000 and a file of 2 MB",
            ct,
            assemble(
                [
                    part("t", [(fill, 300_000)]),
                    part("f", [(fill, 2_000_000)], filename="x"),
                ]
            ),
        )
    )
    cases.append(
        case(
            "a file of 3 MB",
            ct,
            assemble([part("image_0", [(fill, 3_000_000)], filename="x.png")]),
        )
    )
    cases.append(
        case(
            "a file of 3 MB, chunked",
            ct,
            assemble([part("image_0", [(fill, 3_000_000)], filename="x.png")]),
            chunked=True,
        )
    )
    cases.append(
        case(
            "a file of 11 MB and another",
            ct,
            assemble(
                [
                    part("image_0", [(fill, 11_000_000)], filename="x.png"),
                    part("image_1", [(fill, 5)], filename="y.png"),
                    part("other", [(fill, 11_000_000)], filename="z.bin"),
                ]
            ),
        )
    )
    cases.append(
        case(
            "text field in a form with a large file after it",
            ct,
            assemble(
                [
                    part("t", [(fill, 499_999)]),
                    part("f", [(fill, 600_000)], filename="x"),
                ]
            ),
        )
    )

    # What the reader holds while it waits for more: a preamble, headers, or an epilogue.
    for size in (499_000, 500_000, 500_001, 600_000):
        cases.append(
            case(
                f"preamble of {size}",
                ct,
                assemble([part("a", b"1")], preamble=[(ord("p"), size)]),
            )
        )
        cases.append(
            case(
                f"epilogue of {size}",
                ct,
                assemble([part("a", b"1")], epilogue=[(fill, size)]),
            )
        )
        cases.append(
            case(
                f"header of {size}",
                ct,
                assemble(
                    [part("a", b"1", extra=[b"X-Long: ", (ord("h"), size), CRLF])]
                ),
            )
        )
        cases.append(
            case(
                f"no blank line for {size}",
                ct,
                [
                    b'--b\r\nContent-Disposition: form-data; name="a"\r\n',
                    (ord("h"), size),
                ],
            )
        )
        cases.append(case(f"no boundary for {size}", ct, [(fill, size)]))

    # The held data and the size of a read: the limit sits just past one read.
    big = assemble([part("f", [(fill, 3 * CHUNK)], filename="x")])
    for extra in [*range(24), 32, 48, 64, 65, 72, 80, 96, 128, 200]:
        limit = CHUNK + extra
        cases.append(
            case(
                f"held data limit {limit}",
                ct,
                big,
                limits={"max_form_memory_size": limit},
            )
        )

    # A limit under one read fails on the first read. A limit over it does not.
    for limit in (
        CHUNK - 1,
        CHUNK - 2,
        CHUNK - 64,
        CHUNK - 1000,
        CHUNK // 2 + 1,
        10_000,
    ):
        cases.append(
            case(
                f"held data limit {limit}",
                ct,
                big,
                limits={"max_form_memory_size": limit},
            )
        )

    # A preamble or a header that ends inside a read, with more body after it. The reads of 64 KiB
    # hold 458752 bytes after seven of them, so the eighth is refused whatever it holds.
    for size in (
        440_000,
        458_000,
        458_751,
        458_752,
        470_000,
        491_000,
        491_520,
        495_000,
    ):
        after = [part("f", [(fill, 100_000)], filename="x")]
        cases.append(
            case(
                f"preamble of {size} and a file",
                ct,
                assemble(after, preamble=[(ord("p"), size)]),
            )
        )
        cases.append(
            case(
                f"header of {size} and a file",
                ct,
                assemble(
                    [
                        part(
                            "f",
                            [(fill, 100_000)],
                            filename="x",
                            extra=[b"X-Long: ", (ord("h"), size), CRLF],
                        )
                    ]
                ),
            )
        )

    # `MAX_CONTENT_LENGTH` against `Content-Length`, and against a body without a length.
    simple = assemble([part("a", b"1"), part("f", b"data", filename="x")])
    size = body_length(simple)
    for label, content_type, pieces in (
        ("multipart", ct, simple),
        ("urlencoded", URLENCODED, [b"a=1&b=2"]),
        ("json", "application/json", [b'{"a": 1}']),
        ("no content type", None, [b"abc"]),
        ("empty content type", "", [b"abc"]),
    ):
        n = body_length(pieces)
        for max_length in (n - 1, n, n + 1):
            cases.append(
                case(
                    f"{label}, {n} bytes, max {max_length}",
                    content_type,
                    pieces,
                    limits={"max_content_length": max_length},
                )
            )
            cases.append(
                case(
                    f"{label}, {n} bytes, max {max_length}, chunked",
                    content_type,
                    pieces,
                    chunked=True,
                    limits={"max_content_length": max_length},
                )
            )
    cases.append(
        case(
            "declared length over the maximum",
            ct,
            simple,
            length=DEFAULTS["max_content_length"] + 1,
        )
    )
    cases.append(
        case(
            "declared length at the maximum, short body",
            ct,
            simple,
            length=DEFAULTS["max_content_length"],
        )
    )
    cases.append(
        case(
            "declared length over the maximum, json",
            "application/json",
            [b"{}"],
            length=DEFAULTS["max_content_length"] + 1,
        )
    )
    cases.append(
        case(
            "declared length over the maximum, no type",
            None,
            [b"{}"],
            length=DEFAULTS["max_content_length"] + 1,
        )
    )
    cases.append(
        case(
            "declared length over the maximum, empty type",
            "",
            [b"{}"],
            length=DEFAULTS["max_content_length"] + 1,
        )
    )
    cases.append(
        case(
            "declared length over the maximum, urlencoded",
            URLENCODED,
            [b"a=1"],
            length=DEFAULTS["max_content_length"] + 1,
        )
    )

    # Bodies that reach the maximum in several reads, with and without a length.
    for max_length in (CHUNK, 2 * CHUNK, 3 * CHUNK, 100_000, 150_001):
        for delta in (-2, -1, 0, 1, 2):
            total = max_length + delta
            filler = total - body_length(assemble([part("f", b"", filename="x")]))
            if filler < 0:
                continue
            pieces = assemble([part("f", [(fill, filler)], filename="x")])
            limits = {"max_content_length": max_length}
            cases.append(
                case(
                    f"multipart {total} bytes, max {max_length}",
                    ct,
                    pieces,
                    limits=limits,
                )
            )
            cases.append(
                case(
                    f"multipart {total} bytes, max {max_length}, chunked",
                    ct,
                    pieces,
                    chunked=True,
                    limits=limits,
                )
            )
            urlencoded = [b"a=", (ord("v"), total - 2)]
            cases.append(
                case(
                    f"urlencoded {total} bytes, max {max_length}",
                    URLENCODED,
                    urlencoded,
                    limits=limits,
                )
            )
            cases.append(
                case(
                    f"urlencoded {total} bytes, max {max_length}, chunked",
                    URLENCODED,
                    urlencoded,
                    chunked=True,
                    limits=limits,
                )
            )

    # A length that does not match the body.
    for label, content_type, pieces in (
        ("multipart", ct, simple),
        ("urlencoded", URLENCODED, [b"a=1&b=2&c=3"]),
        ("json", "application/json", [b'{"a": 1}']),
    ):
        n = body_length(pieces)
        for declared in (0, 1, 5, n - 1, n + 1, n + 100, n + CHUNK, 10 * CHUNK):
            cases.append(
                case(
                    f"{label}, {n} bytes, declared {declared}",
                    content_type,
                    pieces,
                    length=declared,
                )
            )
    big_pieces = assemble([part("f", [(fill, 200_000)], filename="x")])
    n = body_length(big_pieces)
    for declared in (
        n - CHUNK,
        n - CHUNK - 1,
        n - 1,
        n + 1,
        n + CHUNK,
        n + 2 * CHUNK + 5,
    ):
        cases.append(
            case(
                f"large multipart, {n} bytes, declared {declared}",
                ct,
                big_pieces,
                length=declared,
            )
        )
    big_urlencoded = [b"a=", (ord("v"), 200_000)]
    n = body_length(big_urlencoded)
    for declared in (n - CHUNK, n - 1, n, n + 1, n + CHUNK):
        cases.append(
            case(
                f"large urlencoded, {n} bytes, declared {declared}",
                URLENCODED,
                big_urlencoded,
                length=declared,
            )
        )
    return cases


def record_resets() -> list[dict[str, Any]]:
    """Requests whose connection is reset before the body is complete."""
    cases: list[dict[str, Any]] = []
    ct = multipart()
    fill = ord("x")
    small = assemble([part("a", b"1"), part("f", b"data", filename="x")])
    large = assemble(
        [part("image_0", [(fill, 200_000)], filename="x.png"), part("t", b"text")]
    )
    n_small = body_length(small)
    n_large = body_length(large)
    bad_head = [b"--b\r\nX: y\r\n\r\n", (fill, 200_000)]
    for chunked in (False, True):
        mode = "chunked" if chunked else "length"
        for after in (0, 1, 10, n_small - 1):
            cases.append(
                case(
                    f"small multipart reset after {after}, {mode}",
                    ct,
                    small,
                    chunked=chunked,
                    resets_after=after,
                )
            )
        for after in (
            0,
            CHUNK - 1,
            CHUNK,
            CHUNK + 1,
            2 * CHUNK,
            3 * CHUNK,
            n_large - 1,
        ):
            cases.append(
                case(
                    f"large multipart reset after {after}, {mode}",
                    ct,
                    large,
                    chunked=chunked,
                    resets_after=after,
                )
            )
        for after in (0, 10, CHUNK, 2 * CHUNK):
            cases.append(
                case(
                    f"invalid head, reset after {after}, {mode}",
                    ct,
                    bad_head,
                    chunked=chunked,
                    resets_after=after,
                )
            )
        for after in (0, 5, 100_000, 199_999):
            body = [b"a=", (ord("v"), 200_000)]
            cases.append(
                case(
                    f"urlencoded reset after {after}, {mode}",
                    URLENCODED,
                    body,
                    chunked=chunked,
                    resets_after=after,
                )
            )
        # The first read is refused for size before the reset is met.
        cases.append(
            case(
                f"large field and a reset, {mode}",
                ct,
                assemble([part("t", [(fill, 300_000)])]),
                chunked=chunked,
                resets_after=2 * CHUNK,
                limits={"max_form_memory_size": 100_000},
            )
        )
        cases.append(
            case(
                f"too many parts and a reset, {mode}",
                ct,
                assemble([part(f"f{i}", b"v") for i in range(50)]),
                chunked=chunked,
                resets_after=n_small - 1,
                limits={"max_form_parts": 3},
            )
        )
        # Not a form: the body is not read, so the reset is not met.
        cases.append(
            case(
                f"json and a reset, {mode}",
                "application/json",
                [b"{}"],
                chunked=chunked,
                resets_after=0,
            )
        )
    return cases


def record_urlencoded() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    rng = random.Random(20260305)
    bodies: list[list[Piece]] = [
        [body]
        for body in (
            b"",
            b"a",
            b"a=",
            b"=b",
            b"a=b",
            b"a=b&c=d",
            b"a=b&a=c&b=d",
            b"a=b&&c=d",
            b"&",
            b"a=b;c=d",
            b"a+b=c+d",
            b"a%20b=c%20d",
            b"%41=%42",
            b"%zz=%4",
            b"%",
            b"a=%",
            b"feedback_text=hello+world&selected_options=%5B%22a%22%5D",
            b"feedback_text=&selected_options=",
            b"feedback_text=%E4%B8%AD%E6%96%87&selected_options=%5B%5D&task_id=abc",
            b"a=" + b"%c3%a9" * 3,
            b"a=%ff",
            b"a=%c3%28",
            b"a=%f0%9f%98",
            b"\xc3\xa9=\xc3\xbc",
            "é=ü&中=文".encode(),
            b"a=\xff",
            b"a=\xc3\x28",
            b"\xff",
            b"a=b\x00c",
            b"a=b\r\nc=d",
            b"&".join(b"k%d=v%d" % (i, i) for i in range(3000)),
        )
    ]
    bodies.append([b"a=", (ord("v"), 100_000)])
    bodies.append([b"a=", (ord("v"), 600_000)])
    bodies.append([b"a=", (ord("v"), 300_000), b"\xff"])
    pieces = [
        b"a",
        b"b",
        b"=",
        b"=",
        b"&",
        b"&",
        b"+",
        b"%",
        b"%41",
        b"%2b",
        b"%c3%a9",
        b"%ff",
        b"%e4%b8%ad",
        b"%f0%9f%98",
        b"%zz",
        "é".encode(),
        "中".encode(),
        b"\xff",
        b" ",
        b";",
        b"\n",
    ]
    for _ in range(300):
        bodies.append([b"".join(rng.choice(pieces) for _ in range(rng.randint(1, 14)))])
    types = [
        URLENCODED,
        "application/x-www-form-urlencoded; charset=utf-8",
        "application/x-www-form-urlencoded; charset=iso-8859-1",
        "APPLICATION/X-WWW-FORM-URLENCODED",
        " application/x-www-form-urlencoded ",
    ]
    for index, body in enumerate(bodies):
        text = Blob(*merge(body)).data()[:30]
        for content_type in types if index < 6 else types[:1]:
            cases.append(
                case(f"urlencoded {text!r}, {content_type}", content_type, body)
            )
        cases.append(
            case(f"urlencoded {text!r}, chunked", URLENCODED, body, chunked=True)
        )
    for content_type in (
        "application/x-url-encoded",
        "application/x-www-form-urlencode",
        "text/plain",
        "application/json",
        "application/xml",
        "image/png",
        "application/x-www-form-urlencoded-x",
        "x-application/x-www-form-urlencoded",
    ):
        cases.append(
            case(f"not a form type: {content_type}", content_type, [b"a=b&c=d"])
        )
    return cases


def record_sweeps() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    rng = random.Random(20260306)
    ct = multipart()
    fill = ord("x")

    # Files and text fields whose size puts the closing boundary on the edge of a read.
    tails = {
        "plain": b"",
        "ends in cr": b"\r",
        "ends in lf": b"\n",
        "ends in crlf": b"\r\n",
        "ends in dashes": b"--",
        "ends in a boundary start": b"\r\n--",
        "ends in a boundary name": b"\r\n--b",
        "ends in a boundary and a letter": b"\r\n--bx",
        "ends in a closing boundary start": b"\r\n--b-",
    }
    for kind, filename in (("file", "x"), ("field", None)):
        head = part(
            "f", b"", filename=filename, content_type="application/octet-stream"
        )
        base = body_length(assemble([head]))
        for tail_name, tail in tails.items():
            for edge in (CHUNK, 2 * CHUNK):
                span = range(-14, 15) if edge == CHUNK else range(-3, 4)
                for delta in span:
                    n = edge + delta - base - len(tail)
                    if n < 0:
                        continue
                    pieces = assemble(
                        [
                            part(
                                "f",
                                [(fill, n), tail],
                                filename=filename,
                                content_type="application/octet-stream",
                            )
                        ]
                    )
                    cases.append(
                        case(f"{kind} at {edge}{delta:+d}, {tail_name}", ct, pieces)
                    )
                    if delta % 4 == 0:
                        cases.append(
                            case(
                                f"{kind} at {edge}{delta:+d}, {tail_name}, chunked",
                                ct,
                                pieces,
                                chunked=True,
                            )
                        )
    for nl_name, nl in (("lf", LF), ("cr", CR)):
        head = part("f", b"", filename="x", nl=nl)
        base = body_length(assemble([head], nl=nl))
        for delta in range(-10, 11):
            n = CHUNK + delta - base
            pieces = assemble([part("f", [(fill, n)], filename="x", nl=nl)], nl=nl)
            cases.append(case(f"file at {CHUNK}{delta:+d}, {nl_name}", ct, pieces))
    # A second part right after the edge.
    for delta in range(-30, 31, 3):
        head = part("f", b"", filename="x")
        base = body_length(assemble([head, part("g", b"after")]))
        n = CHUNK + delta - base
        if n < 0:
            continue
        pieces = assemble([part("f", [(fill, n)], filename="x"), part("g", b"after")])
        cases.append(case(f"two parts at {CHUNK}{delta:+d}", ct, pieces))

    # The body cut at every length, with the length of the cut body and with the whole one.
    seeds: list[tuple[str, list[Piece], str]] = [
        (
            "crlf",
            assemble(
                [
                    part("a", b"1"),
                    part(
                        "f", b"data\r\nmore", filename="x.png", content_type="image/png"
                    ),
                ]
            ),
            ct,
        ),
        (
            "lf",
            assemble(
                [part("a", b"1", nl=LF), part("f", b"data", filename="x", nl=LF)], nl=LF
            ),
            ct,
        ),
        ("cr", assemble([part("a", b"1", nl=CR)], nl=CR), ct),
        ("closing", assemble([part("a", b"1")], preamble=b"pre", epilogue=b"post"), ct),
        ("urlencoded", [b"a=b&c=%e4%b8%ad&d=%ff"], URLENCODED),
    ]
    for label, pieces, content_type in seeds:
        data = Blob(*merge(pieces)).data()
        for cut in range(len(data) + 1):
            kept = [data[:cut]]
            cases.append(case(f"{label} cut at {cut}", content_type, kept))
            if cut % 3 == 0:
                cases.append(
                    case(
                        f"{label} cut at {cut}, whole length",
                        content_type,
                        kept,
                        length=len(data),
                    )
                )
            if cut % 5 == 0:
                cases.append(
                    case(
                        f"{label} cut at {cut}, chunked",
                        content_type,
                        kept,
                        chunked=True,
                    )
                )

    # Random changes to well-formed bodies.
    replacements = [
        b"\r",
        b"\n",
        b"\r\n",
        b"-",
        b"--",
        b";",
        b'"',
        b":",
        b" ",
        b"\t",
        b"\x00",
        b"\xff",
        b"b",
        b"=",
        b"\\",
    ]
    for _ in range(900):
        label, pieces, content_type = rng.choice(seeds[:4])
        data = bytearray(Blob(*merge(pieces)).data())
        for _ in range(rng.randint(1, 3)):
            at = rng.randrange(len(data))
            kind = rng.randrange(3)
            piece = (
                rng.choice(replacements)
                if rng.randrange(4)
                else bytes([rng.randrange(256)])
            )
            if kind == 0:
                data[at : at + len(piece)] = piece
            elif kind == 1:
                data[at:at] = piece
            else:
                del data[at : at + rng.randint(1, 4)]
        cases.append(case(f"{label} changed", content_type, [bytes(data)]))

    # Random sequences of the delimiters and headers.
    tokens = [
        b"--b",
        b"--b",
        b"--b--",
        b"\r\n",
        b"\r\n",
        b"\n",
        b"\r",
        b"\r\n\r\n",
        b"\n\n",
        b"\r\r",
        b"--",
        b"-",
        b" ",
        b"\t",
        b'Content-Disposition: form-data; name="a"',
        b'Content-Disposition: form-data; name="f"; filename="x"',
        b"Content-Type: text/plain",
        b":",
        b"x",
        b"abc",
        b"\xff",
        b"\x00",
        b"b",
    ]
    openers = [
        b"",
        b"--b\r\n",
        b'--b\r\nContent-Disposition: form-data; name="a"\r\n\r\n',
        b'\r\n--b\r\nContent-Disposition: form-data; name="f"; filename="x"\r\n\r\n',
    ]
    for _ in range(2200):
        body = rng.choice(openers) + b"".join(
            rng.choice(tokens) for _ in range(rng.randint(0, 40))
        )
        mode = rng.randrange(4)
        cases.append(case("soup", ct, [body], chunked=mode == 0))
    return cases


def main() -> None:
    forms = (
        record_basic()
        + record_headers()
        + record_limits()
        + record_urlencoded()
        + record_resets()
    )
    sweeps = record_sweeps()
    for name, cases in (("forms", forms), ("sweeps", sweeps)):
        print(f"{name}: {len(cases)} cases", file=sys.stderr)
    print(dict(sorted(OUTCOMES.items())), file=sys.stderr)
    write_vectors("uploads_multipart", {"forms": forms})
    write_vectors("uploads_multipart_sweeps", {"sweeps": sweeps})


if __name__ == "__main__":
    main()
