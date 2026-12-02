"""Record vectors for `web::uploads::validator`, from `file_validator.py`.

The validator reads magic numbers and scans bytes. It does not decode pixels and it does not use
Pillow, so the images here are built with `struct` and `zlib`. Every input is the same on every
run: the generators use a seeded `random.Random` and no clock.

Sets:

- `files`: `validate_uploaded_file` for generated images of every format, copies cut short, copies
  with a bad magic number, copies with a payload added, copies with random byte changes, odd names
  and declared MIME types.
- `bombs`: small files that claim a picture of billions of pixels.
- `scan`: the content scan. Every pattern with hits and near misses, payloads at the edges of the
  three windows, and random strings built from pieces of the patterns.
- `limits`: `FileValidator(max_file_size)` for sizes at the edge of the limit.
- `construct`: `FileValidator(n)` for values that are not positive.
- `safe`: `is_safe_image_file`.
- `tables`: the constant tables, so that a change in one is seen.

A file is written as a list of parts, so that a file of a few hundred kilobytes costs a few bytes:
a string is base64 of bytes, and `["fill", byte, count]` repeats one byte.
"""

from __future__ import annotations

import logging
import random
import struct
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _uploads_blob import Blob, b64
from _uploads_images import (
    MIMES,
    NAMES,
    ODD_FILES,
    PNG_SIGNATURE,
    corruptions,
    gif,
    ico,
    jpeg,
    png,
    small_images,
    webp,
)
from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from ai_intervention_agent import file_validator  # noqa: E402
from ai_intervention_agent.file_validator import (  # noqa: E402
    DANGEROUS_EXTENSIONS,
    IMAGE_MAGIC_NUMBERS,
    MALICIOUS_PATTERNS,
    FileValidator,
    is_safe_image_file,
    validate_uploaded_file,
)

WINDOW = 64 * 1024


def result_of(result: Mapping[str, Any]) -> dict[str, Any]:
    return {
        "valid": result["valid"],
        "file_type": result["file_type"],
        "mime_type": result["mime_type"],
        "extension": result["extension"],
        "size": result["size"],
        "warnings": result["warnings"],
        "errors": result["errors"],
    }


def case(
    note: str,
    data: Blob | bytes | None,
    filename: str,
    mime: str | None = None,
    max_file_size: int | None = None,
) -> dict[str, Any]:
    blob = Blob(data) if isinstance(data, bytes) else data
    payload = None if blob is None else blob.data()
    if max_file_size is None:
        result = validate_uploaded_file(payload, filename, mime)
    else:
        result = FileValidator(max_file_size).validate_file(payload, filename, mime)
    return {
        "note": note,
        "data": None if blob is None else blob.spec(),
        "filename": filename,
        "mime": mime,
        "max_file_size": max_file_size,
        "out": result_of(result),
    }


def record_files(rng: random.Random) -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for note, data, name in small_images():
        cases.append(case(f"valid {note}", data, name))
        for corrupted_note, corrupted in corruptions(rng, data):
            cases.append(case(f"{note}: {corrupted_note}", corrupted, name))
    cases.append(case("valid png 300x200", png(300, 200), "big.png", "image/png"))
    cases.append(
        case("valid png 300x200 noise", png(60, 40, noise=3), "big.png", "image/png")
    )

    sample = png(4, 4)
    jpg = jpeg(0xE0, seed=3)
    for name in NAMES:
        cases.append(case(f"name {name[:30]!r}", sample, name))
        cases.append(case(f"name {name[:30]!r} jpeg", jpg, name, "image/jpeg"))
    for mime in MIMES:
        for note, data, name in (
            ("png", sample, "a.png"),
            ("jpeg", jpg, "a.jpg"),
            ("gif", gif(), "a.gif"),
            ("webp", webp(), "a.webp"),
            ("ico", ico(), "a.ico"),
            ("unknown", b"hello there", "a.txt"),
        ):
            cases.append(case(f"mime {mime!r} {note}", data, name, mime))

    cases.append(case("no data", None, "a.png"))
    cases.append(case("no data and no name", None, ""))
    cases.append(case("no name", sample, ""))
    cases.append(case("empty file", b"", "a.png"))
    cases.append(case("empty file with mime", b"", "a.png", "image/png"))
    for number in range(40):
        cases.append(
            case(f"random bytes {number}", rng.randbytes(rng.randint(0, 64)), "r.png")
        )
    for magic in IMAGE_MAGIC_NUMBERS:
        cases.append(case(f"bare magic {magic!r}", magic, "m.bin"))
        cases.append(case(f"magic and one byte {magic!r}", magic + b"\x00", "m.bin"))
        cases.append(
            case(f"magic and text {magic!r}", magic + b"hello world, hello", "m.bin")
        )
    for note, data in ODD_FILES:
        cases.append(case(note, data, "x.png"))
    return cases


def record_bombs() -> list[dict[str, Any]]:
    """Small files that claim a picture of many pixels. The validator does not decode them."""
    cases = []
    for width, height in (
        (1, 1),
        (65535, 65535),
        (2**31 - 1, 2**31 - 1),
        (0, 0),
        (2**32 - 1, 2**32 - 1),
    ):
        data = png(2, 2)
        data = data[:16] + struct.pack(">II", width, height) + data[24:]
        cases.append(
            case(f"png claims {width}x{height}", data, "bomb.png", "image/png")
        )
    return cases


def put(size: int, offset: int, payload: bytes) -> Blob:
    """`size` bytes: the PNG signature, zeros, and `payload` at `offset`."""
    assert offset >= 0 and offset + len(payload) <= size, (size, offset, payload)
    lead = PNG_SIGNATURE[:offset]
    return Blob(
        lead, (0, offset - len(lead)), payload, (0, size - offset - len(payload))
    )


HITS: dict[str, list[bytes]] = {
    "script": [
        b"<script>",
        b"<SCRIPT>",
        b"<ScRiPt src=x>",
        b"<script\n\n>",
        b"<script \xff\xfe>",
    ],
    "script near miss": [
        b"<script",
        b"<scrip>",
        b"< script>",
        b"script>",
        b"<scr\x00ipt>",
    ],
    "javascript": [b"javascript:", b"JAVASCRIPT:", b"JavaScript:alert(1)"],
    "javascript near miss": [b"javascript", b"java script:", b"javascript ;"],
    "eval": [b"eval(", b"eval (", b"EVAL\t(", b"eval\n\r\x0b\x0c (", b"Eval  \t (x)"],
    "eval near miss": [
        b"eval",
        b"eval[",
        b"eval\xa0(",
        b"eval\x85(",
        b"eval\x1c(",
        b"eval\x1f(",
    ],
    "document write": [b"document.write", b"DOCUMENT.WRITE", b"Document.Write("],
    "document write near miss": [
        b"documentxwrite",
        b"document write",
        b"document.\nwrite",
    ],
    "window location": [
        b"window.location",
        b"WINDOW.LOCATION=",
        b"Window.Location.href",
    ],
    "window location near miss": [b"windowxlocation", b"window .location"],
    "php": [b"<?php", b"<?PHP", b"<?PhP echo 1;"],
    "php near miss": [b"<?ph", b"<? php", b"<?xml", b"<?pHq"],
    "short echo var": [
        b"<?=$a",
        b"<?= $a",
        b"<?=\t$_x",
        b"<?=\n\r $Z",
        b"<?=\x0b\x0c$a",
    ],
    "short echo var near miss": [
        b"<?=",
        b"<?=1",
        b"<?= $",
        b"<?= $1",
        b"<?=\xa0$a",
        b"<?=\x85$a",
        b"<? =$a",
    ],
    "short echo tick": [
        b"<?=`ls`",
        b"<?= `ls -la`",
        b"<?=\n`" + b"x" * 100 + b"`",
        b"<?=`a`",
    ],
    "short echo tick near miss": [
        b"<?=``",
        b"<?=`" + b"x" * 101 + b"`",
        b"<?=`a\nb`",
        b"<?=`a\rb`",
        b"<?=`ls",
        b"<?=`",
    ],
    "system": [b"system(", b"SYSTEM (", b"System\t\n("],
    "system near miss": [b"system", b"systems(", b"sys tem("],
    "exec": [b"exec(", b"EXEC (", b"Exec\x0b("],
    "exec near miss": [b"exec", b"exe c(", b"exec\xa0("],
    "shebang": [b"#!/bin/", b"#!/BIN/sh", b"#!/Bin/bash"],
    "shebang near miss": [b"#!/usr/bin/", b"#! /bin/", b"!#/bin/"],
    "rm": [b"rm -rf", b"RM  -RF", b"rm\t-rf /", b"rm\n\r\x0b\x0c-rf"],
    "rm near miss": [b"rm-rf", b"rm -r f", b"rm -fr", b"rm\xa0-rf"],
    "wget": [b"wget ", b"WGET\t", b"Wget\n"],
    "wget near miss": [b"wget", b"wgetx", b"wget\xa0"],
    "curl": [b"curl ", b"CURL\t", b"Curl\r"],
    "curl near miss": [b"curl", b"curls ", b"curl\x85"],
    "union": [b"union select", b"UNION  SELECT", b"Union\tSelect", b"union\n\nselect"],
    "union near miss": [b"unionselect", b"union selec", b"union\xa0select"],
    "drop": [b"drop table", b"DROP TABLE", b"Drop\tTable"],
    "drop near miss": [b"droptable", b"drop tabl"],
    "insert": [b"insert into", b"INSERT  INTO", b"Insert\nInto"],
    "insert near miss": [b"insertinto", b"insert in to", b"insert\xa0into"],
    "delete": [b"delete from", b"DELETE FROM", b"Delete\tFrom"],
    "delete near miss": [b"deletefrom", b"delete fro", b"delete\x85from"],
}

FRAGMENTS = [
    *[bytes([c]) for c in b"<?=$a_1 \t\n\r`>():./#!-x/"],
    b"\x0b",
    b"\x0c",
    b"\xa0",
    b"\x85",
    b"\x00",
    b"\xff",
    b"script",
    b"SCRIPT",
    b"eval",
    b"EVAL",
    b"php",
    b"PHP",
    b"system",
    b"exec",
    b"javascript",
    b"document",
    b"write",
    b"window",
    b"location",
    b"bin",
    b"rm",
    b"rf",
    b"wget",
    b"curl",
    b"union",
    b"select",
    b"drop",
    b"table",
    b"insert",
    b"into",
    b"delete",
    b"from",
]


def swap_case(rng: random.Random, data: bytes) -> bytes:
    """`data` with about a third of its ASCII letters in the other case."""
    out = bytearray(data)
    for index, byte in enumerate(out):
        if (65 <= byte <= 90 or 97 <= byte <= 122) and rng.random() < 0.3:
            out[index] = byte ^ 0x20
    return bytes(out)


def record_scan(rng: random.Random) -> list[dict[str, Any]]:
    """Every pattern with hits and near misses, payloads at window edges, random pieces."""
    cases: list[dict[str, Any]] = []
    # Small files: every payload at the start, after the magic number and late in the file.
    for kind, payloads in HITS.items():
        for payload in payloads:
            for place, offset in (("start", 0), ("after magic", 8), ("late", 1000)):
                size = offset + len(payload) + 3
                cases.append(
                    case(
                        f"{kind} {payload[:24]!r} {place}",
                        put(size, offset, payload),
                        "s.png",
                    )
                )

    # Large files: a payload at the edges of the head, tail and middle windows.
    sizes = [
        WINDOW - 1,
        WINDOW,
        WINDOW + 1,
        2 * WINDOW - 1,
        2 * WINDOW,
        2 * WINDOW + 1,
        2 * WINDOW + 2,
        3 * WINDOW + 5,
        300_000,
    ]
    for size in sizes:
        mid_start = max(0, size // 2 - WINDOW // 2)
        for payload in (b"<?php", b"eval(", b"<script>"):
            width = len(payload)
            offsets = {
                8,
                9,
                WINDOW - width,
                WINDOW - width + 1,
                WINDOW,
                WINDOW + 1,
                size - WINDOW - 1,
                size - WINDOW,
                size - WINDOW + 1,
                size - width,
                size - width - 1,
                mid_start - 1,
                mid_start,
                mid_start + WINDOW - width,
                mid_start + WINDOW - width + 1,
                mid_start + WINDOW,
                size // 2,
            }
            for offset in sorted(offsets):
                if 8 <= offset <= size - width:
                    cases.append(
                        case(
                            f"size {size} {payload!r} at {offset}",
                            put(size, offset, payload),
                            "w.png",
                        )
                    )

    # One pattern in three windows is one error. Two patterns are two errors.
    big = 3 * WINDOW
    cases.append(
        case(
            "one pattern in three windows",
            Blob(
                PNG_SIGNATURE,
                (0, 100),
                b"<?php",
                (0, big // 2),
                b"<?php",
                (0, big // 2),
                b"<?php",
            ),
            "w.png",
        )
    )
    cases.append(
        case(
            "two patterns in two windows",
            Blob(PNG_SIGNATURE, (0, 100), b"<?php", (0, big), b"eval(", (0, 10)),
            "w.png",
        )
    )
    every = b"\n".join(
        payloads[0] for kind, payloads in HITS.items() if "near miss" not in kind
    )
    cases.append(case("every pattern at once", PNG_SIGNATURE + every, "all.png"))
    cases.append(
        case(
            "every pattern at once, upper case",
            PNG_SIGNATURE + every.upper(),
            "all.png",
        )
    )

    # Pictures are compressed, so their pixels look like random bytes. They must pass.
    for number in range(6):
        size = rng.choice([1000, 8000, 30_000])
        cases.append(
            case(
                f"random picture {number}",
                PNG_SIGNATURE + rng.randbytes(size),
                "n.png",
                "image/png",
            )
        )

    # Random strings made of pieces of the patterns: some hit, most are near misses.
    for number in range(3000):
        pieces = b"".join(rng.choice(FRAGMENTS) for _ in range(rng.randint(1, 14)))
        if rng.random() < 0.4:
            pieces = swap_case(rng, pieces)
        cases.append(case(f"pieces {number}", PNG_SIGNATURE + pieces, "p.png"))
    return cases


def record_limits() -> list[dict[str, Any]]:
    cases = []
    sample = png(2, 2)
    size = len(sample)
    for limit in (1, size - 1, size, size + 1, 100, 10 * 1024 * 1024, 2**40):
        cases.append(case(f"limit {limit}", sample, "a.png", None, max_file_size=limit))
    for limit in (10, 11, 12):
        cases.append(
            case(f"empty file, limit {limit}", b"", "a.png", None, max_file_size=limit)
        )
    default_limit = 10 * 1024 * 1024
    for extra in (-1, 0, 1):
        data = Blob(sample, (0, default_limit - len(sample) + extra))
        cases.append(case(f"default limit {extra:+d}", data, "a.png"))
    return cases


def record_construct() -> list[dict[str, Any]]:
    out = []
    for value in (-(2**40), -1, 0, 1, 2, 10 * 1024 * 1024):
        try:
            validator = FileValidator(value)
            out.append(
                {"value": value, "out": {"max_file_size": validator.max_file_size}}
            )
        except ValueError as exc:
            out.append({"value": value, "out": {"error": str(exc)}})
    return out


def record_safe(rng: random.Random) -> list[dict[str, Any]]:
    out = []
    for note, data, name in small_images():
        for corrupted_note, corrupted in [("whole", data), *corruptions(rng, data)[:6]]:
            out.append(
                {
                    "note": f"{note}: {corrupted_note}",
                    "data": b64(corrupted),
                    "filename": name,
                    "out": is_safe_image_file(corrupted, name),
                }
            )
    return out


def record_tables() -> dict[str, Any]:
    return {
        "magic": [
            {
                "magic": b64(magic),
                "extension": info["extension"],
                "mime_type": info["mime_type"],
                "description": info["description"],
                "checked": "additional_check" in info,
            }
            for magic, info in IMAGE_MAGIC_NUMBERS.items()
        ],
        "dangerous": sorted(DANGEROUS_EXTENSIONS),
        "patterns": [pattern.decode("ascii") for pattern in MALICIOUS_PATTERNS],
        "default_max_file_size": file_validator._default_validator.max_file_size,
    }


def main() -> None:
    rng = random.Random(20260301)
    data = {
        "files": record_files(rng),
        "bombs": record_bombs(),
        "scan": record_scan(rng),
        "limits": record_limits(),
        "construct": record_construct(),
        "safe": record_safe(rng),
        "tables": record_tables(),
    }
    write_vectors("uploads_validator", data)


if __name__ == "__main__":
    main()
