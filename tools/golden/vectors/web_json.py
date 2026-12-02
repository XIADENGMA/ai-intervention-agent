"""Record vectors for `web::json`: how the Python server read a request body and wrote JSON.

Three sets. `loads` feeds bytes to `loads_bounded` and writes the value or the refusal.
`code_points` feeds code point lists to `scrub_lone_surrogates`, around the surrogate range.
`flask_json` feeds values to Flask's `jsonify` and writes the bytes it produced.

Decision D1 is left out on purpose: a document with NaN, Infinity or an integer over 64 bits
is accepted by Python and refused by Rust. The recorder skips every case whose value holds one.
"""

from __future__ import annotations

import base64
import json
import math
import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from flask import Flask, jsonify  # noqa: E402

from ai_intervention_agent.text_safety import scrub_lone_surrogates  # noqa: E402
from ai_intervention_agent.web_ui_routes._request_body import (  # noqa: E402
    json_nesting_exceeds,
    loads_bounded,
)

SURROGATE_EDGES = [
    0xD7FF,
    0xD800,
    0xD801,
    0xDBFE,
    0xDBFF,
    0xDC00,
    0xDC01,
    0xDFFE,
    0xDFFF,
    0xE000,
]


def b64(raw: bytes) -> str:
    return base64.b64encode(raw).decode("ascii")


def inside_d1(value: Any) -> bool:
    """Does a parsed value hold something that Rust refuses by decision D1?"""
    stack = [value]
    while stack:
        item = stack.pop()
        if isinstance(item, bool) or item is None:
            continue
        if isinstance(item, int):
            if not (-(2**63) <= item <= 2**64 - 1):
                return True
        elif isinstance(item, float):
            if not math.isfinite(item):
                return True
        elif isinstance(item, list):
            stack.extend(item)
        elif isinstance(item, dict):
            stack.extend(item.values())
    return False


def max_depth(value: Any) -> int:
    """Containers inside each other, counted with an explicit stack."""
    best = 0
    stack = [(value, 1)]
    while stack:
        item, depth = stack.pop()
        if isinstance(item, dict | list):
            best = max(best, depth)
            children = item.values() if isinstance(item, dict) else item
            stack.extend((child, depth + 1) for child in children)
    return best


def record_loads(raw: bytes) -> dict[str, Any] | None:
    try:
        value = loads_bounded(raw)
    except Exception:
        return {"b64": b64(raw), "err": True}
    if inside_d1(value):
        return None
    return {"b64": b64(raw), "ok": value}


def escape(units: list[int]) -> str:
    """JSON string body made of `\\uXXXX` escapes, one per code unit."""
    return "".join(f"\\u{u:04x}" for u in units)


def handcrafted() -> list[bytes]:
    docs: list[bytes] = []
    texts = [
        "{}",
        "[]",
        "null",
        "true",
        "false",
        "0",
        "-0",
        "1.5",
        "1e5",
        '""',
        '"a"',
        '  {"a": 1}  ',
        '{"a": 1, "a": 2}',
        '{"a": 1, "b": 2, "a": 3}',
        '{"": 1}',
        "[1, 2, 3",
        "[1 2]",
        "{'a': 1}",
        '{"a": }',
        "[,]",
        "[1,]",
        "",
        " ",
        "\n",
        "\ufeff{}",
        '"\\x"',
        '"\\u12"',
        '"\\u12G4"',
        '"\\/"',
        '"\t"',
        '"\n"',
        '"\x7f"',
        '"\u2028"',
        '"\ufffd"',
        '"\\ud800"',
        '"\\udbff"',
        '"\\udc00"',
        '"\\udfff"',
        '"\\ud7ff"',
        '"\\ue000"',
        '"\\ud800\\udc00"',
        '"\\udbff\\udfff"',
        '"\\ud800\\ud800"',
        '"\\udc00\\ud800"',
        '"\\ud800\\u0041"',
        '"\\ud800\\uZZZZ"',
        '"\\ud800x"',
        '"x\\ud800"',
        '"\\\\ud800"',
        '"\\\\\\ud800"',
        '"\\ud83d\\ude00"',
        '"\\uD83D\\uDE00"',
        '"\\uD83d\\uDe00"',
        '{"\\ud800": 1}',
        '{"\\ud800": 1, "\\ud801": 2}',
        '{"a": 0, "\\ud800": 1, "b": 2, "\\ud801": 3}',
        '{"\\ud800": {"\\ud800": [1, "\\ud800"]}}',
        '["\\ud800", {"k\\udc00": "v\\udc00"}]',
        "[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[1]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]",
        '{"a": {"a": {"a": {"a": {"a": {"a": {"a": {"a": {"a": {"a": 1}}}}}}}}}}',
        "9223372036854775807",
        "-9223372036854775808",
        "18446744073709551615",
        "0.1",
        "1E2",
        "-1.5e-3",
        "1.0",
        "100000000000000000000.0",
        "[1e2, 2E+2, 3e-2]",
        "01",
        "+1",
        ".5",
        "1.",
        "[1]x",
        "[1][2]",
        "tru",
        "True",
        "None",
    ]
    for text in texts:
        docs.append(text.encode("utf-8"))
    for depth in (1, 2, 31, 32, 33, 34, 40, 64, 100, 127, 128, 129, 200, 1000):
        docs.append(("[" * depth + "]" * depth).encode())
        docs.append((('{"a":' * depth) + "1" + ("}" * depth)).encode())
        docs.append((("[" * depth) + "1" + ("]" * depth)).encode())
    # Mixed nesting: the limit counts containers of both kinds.
    for depth in (31, 32, 33):
        inner = "1"
        for i in range(depth):
            inner = f"[{inner}]" if i % 2 else f'{{"k":{inner}}}'
        docs.append(inner.encode())
    # Wide documents do not count as deep.
    docs.append(("[" + ",".join(["[]"] * 5000) + "]").encode())
    docs.append(("[" + ",".join(["[[[[1]]]]"] * 300) + "]").encode())
    # Raw bytes: invalid UTF-8, the surrogatepass form, BOMs and the wide encodings.
    docs += [
        b'"\xff"',
        b'"\xc3"',
        b'"\xc0\x80"',
        b'"\xf4\x90\x80\x80"',
        b'"\xed\xa0\x80"',
        b'"\xed\xaf\xbf"',
        b'"\xed\xb0\x80"',
        b'"\xed\xbf\xbf"',
        b'"\xed\xa0\xbd\xed\xb8\x80"',
        b'{"\xed\xa0\x80": 1}',
        b'{"\xed\xa0\x80": 1, "\xed\xa0\x81": 2}',
        b"\xed\xa0\x80",
        b"[1,\xed\xa0\x80]",
        b'"\xed\x9f\xbf"',
        b'"\xee\x80\x80"',
        b"\xef\xbb\xbf[1]",
        b"\xef\xbb\xbf\xef\xbb\xbf[1]",
        b"\xef\xbb\xbf",
        b"\xef\xbb",
    ]
    sample = '{"a": ["é", "\u4e2d", "\U0001f600", "\\ud800"], "b": 1}'
    for codec in (
        "utf-16",
        "utf-16-le",
        "utf-16-be",
        "utf-32",
        "utf-32-le",
        "utf-32-be",
    ):
        docs.append(sample.encode(codec, errors="surrogatepass"))
        docs.append("[1]".encode(codec))
        docs.append("[]".encode(codec))
        docs.append(b"\x00" + "[1]".encode(codec))
        docs.append("[1]".encode(codec)[:-1])
    lone = '["' + chr(0xD800) + '"]'
    docs.append(lone.encode("utf-16-le", errors="surrogatepass"))
    docs.append(lone.encode("utf-16-be", errors="surrogatepass"))
    docs.append(lone.encode("utf-32-le", errors="surrogatepass"))
    docs.append(b"\xff\xfe\x00\xd8")
    docs.append(b"\xfe\xff\xd8\x00")
    docs.append(b"\x00\x00\x11\x00\x00\x00")
    docs.append(b"[\x00]\x00")
    docs.append(b"\x00[")
    docs.append(b"\x00")
    docs.append(b"[\x00")
    docs.append(b"a\x00\x00\x00")
    return docs


def random_documents(rng: random.Random, count: int) -> list[bytes]:
    """Random JSON text with surrogate escapes in strings and keys, deep and shallow."""
    pieces = [
        "a",
        "b",
        " ",
        "\\n",
        "\\\\",
        '\\"',
        "\\/",
        "\u00e9",
        "\u4e2d",
        "\U0001f600",
        "\\u00e9",
        "\\u0000",
        "\\ud83d\\ude00",
        "\\ud800",
        "\\udbff",
        "\\udc00",
        "\\udfff",
        "\\ud7ff",
        "\\ue000",
        "\\uD800",
        "\\\\ud800",
    ]

    def text() -> str:
        return "".join(rng.choice(pieces) for _ in range(rng.randint(0, 5)))

    def value(depth: int) -> str:
        roll = rng.random()
        if depth > 0 and roll < 0.25:
            items = ",".join(value(depth - 1) for _ in range(rng.randint(0, 3)))
            return f"[{items}]"
        if depth > 0 and roll < 0.5:
            fields = ",".join(
                f'"{text()}":{value(depth - 1)}' for _ in range(rng.randint(0, 3))
            )
            return f"{{{fields}}}"
        if roll < 0.7:
            return f'"{text()}"'
        if roll < 0.8:
            return str(rng.randint(-1000, 1000))
        if roll < 0.85:
            return rng.choice(["true", "false", "null", "1.5", "-0.25", "1e3", "2E-2"])
        return f'"{text()}"'

    docs = []
    for _ in range(count):
        depth = rng.choice([1, 2, 3, 4, 6, 10, 20, 31, 32, 33, 35])
        # A deep chain is cheap to build and exercises the limit exactly.
        if rng.random() < 0.3:
            chain = value(1)
            for i in range(depth):
                chain = f"[{chain}]" if i % 2 else f'{{"{text()}":{chain}}}'
            docs.append(chain.encode("utf-8"))
        else:
            docs.append(value(min(depth, 6)).encode("utf-8"))
    return docs


def mutate(rng: random.Random, docs: list[bytes], count: int) -> list[bytes]:
    out = []
    for _ in range(count):
        raw = bytearray(rng.choice(docs))
        if not raw:
            continue
        for _ in range(rng.randint(1, 3)):
            if not raw:
                break
            kind = rng.random()
            pos = rng.randrange(len(raw))
            if kind < 0.4:
                raw[pos] = rng.choice(b'[]{}",:\\ u0123456789abcdefABCDEF-+.eE tfn')
            elif kind < 0.7:
                del raw[pos]
            else:
                raw.insert(pos, rng.choice(b'[]{}",:\\ u0123456789abcdef'))
        out.append(bytes(raw))
    return out


def code_point_cases(rng: random.Random) -> list[dict[str, Any]]:
    cases = []
    lists: list[list[int]] = [[]]
    for edge in SURROGATE_EDGES:
        lists.append([edge])
        lists.append([0x61, edge, 0x62])
        lists.append([edge, edge])
    lists += [
        [0xD800, 0xDC00],
        [0xDBFF, 0xDFFF],
        [0xDC00, 0xD800],
        [0x1F600],
        [0x10FFFF],
        [0x0, 0x7F, 0x80, 0xFF, 0x100, 0xFFFF],
    ]
    pool = [
        0x41,
        0xE9,
        0x4E2D,
        0x1F600,
        0xD7FF,
        0xD800,
        0xDBFF,
        0xDC00,
        0xDFFF,
        0xE000,
        0xFFFD,
        0x10FFFF,
    ]
    for _ in range(300):
        lists.append([rng.choice(pool) for _ in range(rng.randint(0, 8))])
    for points in lists:
        text = "".join(chr(p) for p in points)
        cleaned = scrub_lone_surrogates(text)
        cases.append({"in": points, "out": [ord(c) for c in cleaned]})
    return cases


def flask_json_cases(rng: random.Random) -> list[dict[str, Any]]:
    app = Flask("vectors")
    values: list[Any] = [
        {},
        [],
        None,
        True,
        1,
        -1,
        0,
        2**63 - 1,
        1.5,
        0.1,
        1e22,
        1e-7,
        100.0,
        -0.0,
        "",
        "plain",
        "\u00e9\u4e2d",
        "\U0001f600",
        "\x00\x1f\x7f",
        '"\\/',
        "\n\r\t\b\f",
        "\u2028\u2029",
        {"b": 1, "a": 2},
        {"success": False, "error": "not_found"},
        {"z": {"b": 1, "a": [3, {"y": 1, "x": 2}]}},
        {"\u00e9": 1, "e": 2, "\U0001f600": 3, "\uffff": 4},
        {"B": 1, "a": 2, "A": 3, "_": 4},
        {"status": "error", "error": "invalid_json", "message": "x \u4e2d y"},
    ]
    for text in tricky_strings(31, 120, 12):
        text = "".join(c for c in text if not 0xD800 <= ord(c) <= 0xDFFF)
        values.append(text)
        values.append({text: [text, 1]})
    cases = []
    with app.app_context():
        for value in values:
            cases.append(
                {"value": value, "json": jsonify(value).get_data(as_text=True)}
            )
    return cases


def main() -> None:
    rng = random.Random(41)
    docs = handcrafted()
    docs += random_documents(rng, 700)
    docs += mutate(rng, docs[:200] + docs[-700:], 700)
    loads_cases = []
    seen = set()
    for raw in docs:
        if raw in seen:
            continue
        seen.add(raw)
        case = record_loads(raw)
        if case is not None:
            loads_cases.append(case)

    nesting_cases = []
    for raw in docs:
        try:
            value = json.loads(raw)
        except Exception:
            continue
        # serde_json stops at depth 128, so a deeper document cannot be loaded for the replay.
        if inside_d1(value) or max_depth(value) > 100:
            continue
        for limit in (0, 1, 2, 5, 32):
            nesting_cases.append(
                {
                    "b64": b64(raw),
                    "limit": limit,
                    "exceeds": json_nesting_exceeds(value, limit),
                }
            )
        if len(nesting_cases) > 4000:
            break

    write_vectors(
        "web_json",
        {
            "loads": loads_cases,
            "nesting": nesting_cases,
            "code_points": code_point_cases(rng),
            "flask_json": flask_json_cases(rng),
        },
    )


main()
