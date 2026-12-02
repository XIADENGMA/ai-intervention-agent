"""Record vectors for `web::uploads::prompt_images`, from `parse_prompt_images` and
`sniff_image_mime` of `local_images.py`.

`parse_prompt_images` checks the `prompt_images` field of `POST /api/tasks`. Each entry is a dict
with base64 in `data`. An entry that is not an image, or is over a limit, becomes `None` so that
the later images keep their positions. `sniff_image_mime` names the format of a file from its first
bytes.

A case of `parse` is a JSON value and the limits. The module constants `MAX_IMAGES`,
`MAX_IMAGE_BYTES` and `MAX_TOTAL_BYTES` are set for each case, so that a limit can be tested with a
few dozen bytes. A long value is written as a descriptor, which the recorder and the Rust test both
expand before they call:

- `{"$bytes": parts}` is the base64 text of the bytes of a list of parts, as in `_uploads_blob.py`.
- `{"$repeat": [text, count]}` is `text * count`.

The result is a list. An image is `{"mime_type", "size", "sha256"}`, a refused entry is `null`.

Every input is the same on every run: the generators use seeded `random.Random` objects.

Sets:

- `parse`: the cases above.
- `sniff`: a head of a file and the type that `sniff_image_mime` names for it.
- `limits`: the module constants.
"""

from __future__ import annotations

import base64
import hashlib
import random
import struct
import sys
from collections import Counter
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _uploads_blob import Blob, b64
from _uploads_images import PNG_SIGNATURE, bmp, gif, jpeg, png, small_images, webp
from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

AVIF = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1miaf"
AVIS = b"\x00\x00\x00\x1cftypavis" + b"\x00" * 8
SAMPLES: list[tuple[str, bytes, str]] = [
    ("png", png(1, 1), "image/png"),
    ("jpeg", jpeg(0xE0), "image/jpeg"),
    ("gif 87a", gif(b"87a"), "image/gif"),
    ("gif 89a", gif(b"89a"), "image/gif"),
    ("webp", webp(), "image/webp"),
    ("bmp", bmp(2, 2), "image/bmp"),
    ("avif", AVIF, "image/avif"),
    ("avis", AVIS, "image/avif"),
]
PNG_BYTES = SAMPLES[0][1]

MIB = 1024 * 1024
REAL = {
    "max_images": li.MAX_IMAGES,
    "max_image_bytes": li.MAX_IMAGE_BYTES,
    "max_total_bytes": li.MAX_TOTAL_BYTES,
}
OUTCOMES: Counter[str] = Counter()

# Characters that a decoder may treat in its own way: the padding, every kind of space, the
# alphabet of URLs, a control character, and text outside ASCII.
JUNK = [
    "=",
    " ",
    "\n",
    "\r",
    "\t",
    "\x0b",
    "\x0c",
    "\x00",
    "\x7f",
    "-",
    "_",
    "!",
    ".",
    ",",
    "\u00e9",
    "\u00a0",
    "\u2028",
    "\u0660",
    "\uff21",
    "\U0001f600",
]


def sized(size: int) -> dict[str, Any]:
    """A descriptor for a PNG signature followed by zeros, `size` bytes long."""
    if size < len(PNG_SIGNATURE):
        return {"$bytes": Blob(PNG_SIGNATURE[:size]).spec()}
    return {"$bytes": Blob(PNG_SIGNATURE, (0, size - len(PNG_SIGNATURE))).spec()}


def encoded(data: bytes) -> dict[str, Any]:
    """An entry of `prompt_images` that holds `data`."""
    return {"data": b64(data)}


def expand(value: Any) -> Any:
    """Replace the descriptors of a case by the texts that they stand for."""
    if isinstance(value, dict) and set(value) == {"$bytes"}:
        return b64(Blob(*_parts(value["$bytes"])).data())
    if isinstance(value, dict) and set(value) == {"$repeat"}:
        text, count = value["$repeat"]
        return text * count
    if isinstance(value, dict):
        return {key: expand(item) for key, item in value.items()}
    if isinstance(value, list):
        return [expand(item) for item in value]
    return value


def _parts(spec: list[Any]) -> list[bytes | tuple[int, int]]:
    out: list[bytes | tuple[int, int]] = []
    for part in spec:
        if isinstance(part, str):
            out.append(base64.b64decode(part))
        else:
            out.append((part[1], part[2]))
    return out


def image_json(image: li.PromptImage | None) -> Any:
    if image is None:
        return None
    return {
        "mime_type": image.mime_type,
        "size": len(image.data),
        "sha256": hashlib.sha256(image.data).hexdigest(),
    }


def run(raw: Any, limits: dict[str, int]) -> list[Any]:
    names = {
        "MAX_IMAGES": limits["max_images"],
        "MAX_IMAGE_BYTES": limits["max_image_bytes"],
        "MAX_TOTAL_BYTES": limits["max_total_bytes"],
    }
    saved = {name: getattr(li, name) for name in names}
    li.__dict__.update(names)
    try:
        result = li.parse_prompt_images(expand(raw))
    finally:
        li.__dict__.update(saved)
    assert isinstance(result, tuple)
    out = [image_json(image) for image in result]
    OUTCOMES[
        "not a list"
        if not isinstance(raw, list)
        else f"{sum(item is not None for item in out)} of {len(out)}"
    ] += 1
    return out


def case(note: str, raw: Any, limits: dict[str, int] | None = None) -> dict[str, Any]:
    settings = {**REAL, **(limits or {})}
    return {"note": note, "raw": raw, "limits": settings, "out": run(raw, settings)}


def record_shapes() -> list[dict[str, Any]]:
    """What the field may be, and what an entry may be."""
    good = encoded(PNG_BYTES)
    cases = [
        case("none", None),
        case("empty object", {}),
        case("object holding the list", {"prompt_images": [good]}),
        case("a string", "x"),
        case("the text of an image", b64(PNG_BYTES)),
        case("an integer", 5),
        case("a float", 5.5),
        case("true", True),
        case("false", False),
        case("an empty list", []),
        case("one good entry", [good]),
        case("a list in a list", [[good]]),
        case("entries that are texts", [b64(PNG_BYTES), "x"]),
        case("entries that are numbers", [1, 2.5, 0]),
        case("entries that are null", [None, None]),
        case("entries that are booleans", [True, False]),
        case("entries that are lists", [[], [1], [good]]),
        case("an entry without data", [{"mime_type": "image/png"}]),
        case("an empty entry", [{}]),
        case("data is null", [{"data": None}]),
        case("data is an integer", [{"data": 5}]),
        case("data is a float", [{"data": 1.5}]),
        case("data is true", [{"data": True}]),
        case("data is a list", [{"data": [b64(PNG_BYTES)]}]),
        case("data is an object", [{"data": good}]),
        case("data is empty", [{"data": ""}]),
        case("data is a space", [{"data": " "}]),
        case("data is a newline", [{"data": "\n"}]),
        case("data is padding", [{"data": "="}]),
        case("data is four paddings", [{"data": "===="}]),
        case("the key is in upper case", [{"DATA": b64(PNG_BYTES)}]),
        case("the key is Data", [{"Data": b64(PNG_BYTES)}]),
        case("extra keys", [{"data": b64(PNG_BYTES), "x": 1, "filename": "a.png"}]),
        case(
            "the first of two keys is not special",
            [{"mime_type": "image/gif", "data": b64(PNG_BYTES)}],
        ),
        case(
            "positions are kept",
            [
                encoded(PNG_BYTES),
                {"data": "!!not base64!!"},
                "not a dict",
                encoded(b"<html>"),
                {"data": ""},
                {"data": 5},
                {"mime_type": "image/png"},
                encoded(jpeg(0xE0)),
            ],
        ),
    ]
    for claim in (None, 5, "", "text/html", "image/jpeg", "image/png", ["image/png"]):
        cases.append(
            case(
                f"the claimed type {claim!r} is ignored",
                [{"mime_type": claim, "data": b64(PNG_BYTES)}],
            )
        )
    return cases


def record_images() -> list[dict[str, Any]]:
    cases = []
    for note, data, _ in SAMPLES:
        cases.append(case(f"one {note}", [encoded(data)]))
    cases.append(case("every format", [encoded(data) for _, data, _ in SAMPLES]))
    cases.append(
        case("every format, backwards", [encoded(data) for _, data, _ in SAMPLES[::-1]])
    )
    for note, data, _ in small_images():
        cases.append(case(f"a file the validator knows: {note}", [encoded(data)]))
    for size in range(40):
        cases.append(case(f"a signature of {size} bytes", [encoded(PNG_BYTES[:size])]))
    return cases


def b64_variants(text: str, rng: random.Random) -> list[tuple[str, str]]:
    """Changes of one valid text of base64 that a decoder may take or refuse."""
    out: list[tuple[str, str]] = [("as it is", text)]
    for length in range(1, len(text)):
        out.append((f"cut to {length}", text[:length]))
    suffixes = [
        "=",
        "==",
        "===",
        "====",
        "A",
        "AA",
        "AAA",
        "AAAA",
        "AAAAA",
        "\n",
        " ",
        "\r\n",
        "\t",
        "\x00",
        "=\n",
        "==\n",
        "=A",
        "==A",
        "=AA",
        "A=",
        "A==",
        "A===",
        "=A=",
        "=-",
        "\u00e9",
    ]
    for suffix in suffixes:
        out.append((f"suffix {suffix!r}", text + suffix))
        out.append((f"prefix {suffix!r}", suffix + text))
    positions = sorted(
        {
            0,
            1,
            2,
            3,
            4,
            5,
            8,
            11,
            len(text) // 2,
            len(text) - 3,
            len(text) - 2,
            len(text) - 1,
        }
    )
    for position in positions:
        if not 0 <= position < len(text):
            continue
        out.append((f"delete at {position}", text[:position] + text[position + 1 :]))
        for junk in JUNK:
            out.append(
                (
                    f"insert {junk!r} at {position}",
                    text[:position] + junk + text[position:],
                )
            )
            out.append(
                (
                    f"replace at {position} by {junk!r}",
                    text[:position] + junk + text[position + 1 :],
                )
            )
    out.append(("urlsafe alphabet", text.replace("+", "-").replace("/", "_")))
    out.append(("twice", text + text))
    out.append(("twice with a newline", text + "\n" + text))
    for _ in range(12):
        chars = list(text)
        for _ in range(rng.randint(1, 3)):
            chars[rng.randrange(len(chars))] = rng.choice(JUNK)
        out.append(("random damage", "".join(chars)))
    return out


def record_base64() -> list[dict[str, Any]]:
    """The decoding rules: the alphabet, the padding, the length, and the characters left over."""
    rng = random.Random(1)
    cases = []
    # Three lengths for the three kinds of padding, and bytes that give `+` and `/`.
    payloads = [
        ("no padding", PNG_SIGNATURE + b"x"),
        ("one pad", PNG_SIGNATURE),
        ("two pads", PNG_SIGNATURE + b"xy"),
        ("plus and slash", PNG_SIGNATURE + b"\xfb\xff\xbe\xfb\xef\xbf"),
        ("plus and slash, one pad", PNG_SIGNATURE + b"\xfb\xff\xbe\xfb\xef"),
    ]
    texts = [(note, b64(data)) for note, data in payloads]
    for note, text in texts:
        for change, variant in b64_variants(text, rng):
            cases.append(case(f"{note}: {change}", [{"data": variant}]))
    for left_note, left in texts[:3]:
        for right_note, right in texts[:3]:
            cases.append(
                case(f"{left_note} then {right_note}", [{"data": left + right}])
            )
    # Bits left over after the last character do not matter.
    cases.append(case("leftover bits set", [{"data": "iVBORw0KGgp="}]))
    cases.append(case("leftover bits set, two pads", [{"data": "iVBORw0KGgoAAA=="}]))
    cases.append(case("leftover bits set, no padding", [{"data": "iVBORw0KGgoAAAAB"}]))
    # A tail after the signature that may or may not be well formed.
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    for number in range(500):
        length = rng.randint(0, 20)
        tail = "".join(
            rng.choice(alphabet if rng.random() < 0.8 else alphabet + "=" * 8 + " \n-_")
            for _ in range(length)
        )
        cases.append(
            case(
                f"signature and a random tail {number}",
                [{"data": "iVBORw0KGgo" + tail}],
            )
        )
    for number in range(100):
        length = rng.randint(1, 30)
        text = "".join(rng.choice(alphabet + "=") for _ in range(length))
        cases.append(case(f"random text {number}", [{"data": text}]))
    return cases


def record_limits() -> list[dict[str, Any]]:
    """The count, the size of an image and the sum, with limits of a few dozen bytes."""
    rng = random.Random(2)
    cases = []
    for max_images in (1, 2, 3, 8):
        for count in range(max_images + 3):
            cases.append(
                case(
                    f"{count} images, at most {max_images}",
                    [encoded(PNG_BYTES) for _ in range(count)],
                    {"max_images": max_images},
                )
            )
        cases.append(
            case(
                f"bad entries count toward {max_images}",
                [
                    {"data": "!"},
                    None,
                    encoded(PNG_BYTES),
                    encoded(PNG_BYTES),
                    encoded(PNG_BYTES),
                ],
                {"max_images": max_images},
            )
        )
    sizes = [8, 9, 10, 11, 12, 13, 19, 20, 21, 50, 99, 100, 101, 1000]
    for image_limit in (8, 12, 20, 100):
        for size in sizes:
            cases.append(
                case(
                    f"an image of {size} bytes, limit {image_limit}",
                    [{"data": sized(size)}],
                    {"max_image_bytes": image_limit},
                )
            )
    for total in (8, 20, 50, 100):
        for image_limit in (20, 1000):
            for sequence in (
                [20, 20, 20],
                [8, 8, 8, 8, 8, 8],
                [9, 8, 50, 8],
                [total, 8],
                [total - 8, 8, 8],
                [total - 7, 8, 8],
                [total + 1, 8, 8],
                [total // 2, total // 2 + 1, 8],
                [total, total, total],
            ):
                cases.append(
                    case(
                        f"sizes {sequence}, total limit {total}, image limit {image_limit}",
                        [{"data": sized(max(size, 0))} for size in sequence],
                        {"max_total_bytes": total, "max_image_bytes": image_limit},
                    )
                )
    cases.append(
        case(
            "the budget is spent, then nothing fits",
            [{"data": sized(8)}, {"data": sized(8)}, {"data": sized(8)}],
            {"max_total_bytes": 16},
        )
    )
    cases.append(
        case(
            "a total limit of zero",
            [{"data": sized(8)}, {"data": sized(8)}],
            {"max_total_bytes": 0},
        )
    )
    cases.append(
        case(
            "an image limit of zero",
            [{"data": sized(8)}, {"data": sized(8)}],
            {"max_image_bytes": 0},
        )
    )
    # A string that is longer than any encoding of an image under the limit.
    for image_limit in (0, 1, 3, 8, 30, 100):
        longest = image_limit * 4 // 3 + 8
        for length in (longest - 1, longest, longest + 1, longest + 2, longest + 40):
            if length < 1:
                continue
            cases.append(
                case(
                    f"a text of {length} characters, limit {image_limit}",
                    [{"data": {"$repeat": ["A", length]}}],
                    {"max_image_bytes": image_limit},
                )
            )
    for _ in range(300):
        sequence = [rng.choice([*sizes, 0, 3, 7]) for _ in range(rng.randint(0, 6))]
        cases.append(
            case(
                f"random sizes {sequence}",
                [{"data": sized(size)} for size in sequence],
                {
                    "max_images": rng.choice([1, 2, 3, 4, 8]),
                    "max_image_bytes": rng.choice([8, 10, 20, 50, 100]),
                    "max_total_bytes": rng.choice([8, 16, 30, 60, 120, 1000]),
                },
            )
        )
    return cases


def record_real() -> list[dict[str, Any]]:
    """The limits of the Web UI: 8 images, 8 MiB each and 16 MiB together."""
    cases = []
    for size in (8 * MIB - 1, 8 * MIB, 8 * MIB + 1):
        cases.append(case(f"one image of {size} bytes", [{"data": sized(size)}]))
    cases.append(
        case(
            "three images of 8 MiB",
            [{"data": sized(8 * MIB)} for _ in range(3)],
        )
    )
    cases.append(
        case(
            "two images of 8 MiB fill the budget to the byte",
            [
                {"data": sized(8 * MIB)},
                {"data": sized(8 * MIB - 8)},
                {"data": sized(8)},
            ],
        )
    )
    cases.append(
        case(
            "one byte over the budget",
            [
                {"data": sized(8 * MIB)},
                {"data": sized(8 * MIB - 8)},
                {"data": sized(9)},
            ],
        )
    )
    cases.append(
        case(
            "nine images of 2 MiB",
            [{"data": sized(2 * MIB)} for _ in range(9)],
        )
    )
    cases.append(
        case(
            "the eighth image is one byte too many",
            [{"data": sized(2 * MIB)} for _ in range(7)]
            + [{"data": sized(2 * MIB + 1)}, {"data": sized(8)}],
        )
    )
    cases.append(
        case(
            "a large text that is not base64",
            [{"data": {"$repeat": ["!", 20 * MIB]}}, encoded(PNG_BYTES)],
        )
    )
    return cases


def record_random() -> list[dict[str, Any]]:
    rng = random.Random(3)
    cases = []
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/="
    for number in range(400):
        items: list[Any] = []
        for _ in range(rng.randint(0, 11)):
            kind = rng.randrange(8)
            if kind <= 2:
                _, data, _ = rng.choice(SAMPLES)
                items.append(
                    {
                        "data": b64(data),
                        "mime_type": rng.choice([None, "image/png", "x"]),
                    }
                )
            elif kind == 3:
                _, data, _ = rng.choice(SAMPLES)
                text = list(b64(data))
                text[rng.randrange(len(text))] = rng.choice(JUNK + list(alphabet))
                items.append({"data": "".join(text)})
            elif kind == 4:
                items.append(
                    {
                        "data": "".join(
                            rng.choice(alphabet) for _ in range(rng.randint(0, 40))
                        )
                    }
                )
            elif kind == 5:
                items.append(rng.choice([None, 1, "x", [], {}, True, 2.5]))
            elif kind == 6:
                items.append({"data": rng.choice([None, 1, [], {}, True, ""])})
            else:
                items.append({"data": sized(rng.randint(0, 60))})
        cases.append(
            case(
                f"random list {number}",
                items,
                {
                    "max_images": rng.choice([2, 4, 8, 8]),
                    "max_image_bytes": rng.choice([30, 60, 1000, li.MAX_IMAGE_BYTES]),
                    "max_total_bytes": rng.choice([50, 100, 200, li.MAX_TOTAL_BYTES]),
                },
            )
        )
    return cases


def sniff_case(note: str, head: bytes) -> dict[str, Any]:
    mime = li.sniff_image_mime(head)
    OUTCOMES[f"sniff {mime}"] += 1
    return {"note": note, "head": Blob(head).spec(), "out": mime}


def record_sniff() -> list[dict[str, Any]]:
    rng = random.Random(4)
    heads: list[tuple[str, bytes]] = []
    for note, data, _ in SAMPLES:
        for cut in range(40):
            heads.append((f"{note} cut to {cut}", data[:cut]))
        for index in range(min(len(data), 20)):
            for flip in (0x01, 0x20, 0x80, 0xFF):
                changed = bytearray(data)
                changed[index] ^= flip
                heads.append((f"{note}, byte {index} xor {flip:02x}", bytes(changed)))
    for note, data, _ in small_images():
        heads.append((f"file: {note}", data[:32]))
        heads.append((f"whole file: {note}", data))
    for marker in range(256):
        heads.append(
            (
                f"jpeg marker {marker:02x}",
                bytes([0xFF, 0xD8, 0xFF, marker]) + b"\x00" * 8,
            )
        )
    for tail in (b"87a", b"89a", b"88a", b"89", b"87A", b"89b", b""):
        heads.append((f"GIF{tail!r}", b"GIF" + tail))
        heads.append((f"gif lower case {tail!r}", b"gif" + tail))
    # The header of a BMP names the size of the next header, which tells a bitmap from text.
    for size in [*range(160), 255, 256, 295, 296, 2**16 + 40, 2**31, 2**32 - 1]:
        head = b"BM" + b"\x00" * 12 + struct.pack("<I", size) + b"\x00" * 14
        heads.append((f"bmp, header of {size}", head))
        heads.append((f"bmp, header of {size}, short", head[:18]))
        heads.append(
            (
                f"bmp, header of {size}, big endian",
                b"BM" + b"\x00" * 12 + struct.pack(">I", size),
            )
        )
    for length in range(24):
        heads.append(
            (
                f"bmp of {length} bytes",
                (b"BM" + b"\x00" * 12 + struct.pack("<I", 40))[:length],
            )
        )
    heads.append(("bmp in lower case", b"bm" + b"\x00" * 12 + struct.pack("<I", 40)))
    heads.append(
        (
            "bmp with a header of 40 at 13",
            b"BM" + b"\x00" * 11 + struct.pack("<I", 40) + b"\x00",
        )
    )
    heads.append(
        ("bmp with a header of 40 at 15", b"BM" + b"\x00" * 13 + struct.pack("<I", 40))
    )
    # RIFF with its form type at 8.
    for form in (b"WEBP", b"WEBQ", b"webp", b"WAVE", b"AVI ", b"\x00\x00\x00\x00"):
        for length in range(17):
            heads.append(
                (
                    f"RIFF {form!r} cut to {length}",
                    (b"RIFF\x24\x00\x00\x00" + form + b"VP8 ")[:length],
                )
            )
    heads.append(("riff in lower case", b"riff\x00\x00\x00\x00WEBP"))
    heads.append(("WEBP at 4", b"RIFFWEBP\x00\x00\x00\x00"))
    # ftyp at 4 and a brand at 8.
    for brand in (
        b"avif",
        b"avis",
        b"AVIF",
        b"avic",
        b"heic",
        b"mif1",
        b"msf1",
        b"isom",
        b"mp42",
        b"\x00\x00\x00\x00",
    ):
        for length in range(17):
            heads.append(
                (
                    f"ftyp {brand!r} cut to {length}",
                    (b"\x00\x00\x00\x1cftyp" + brand + b"\x00\x00\x00\x00")[:length],
                )
            )
    heads.append(("FTYP in upper case", b"\x00\x00\x00\x1cFTYPavif"))
    heads.append(("ftyp at 3", b"\x00\x00\x1cftypavif"))
    heads.append(("ftyp at 5", b"\x00\x00\x00\x00\x1cftypavif"))
    heads.append(("any size before ftyp", b"\xde\xad\xbe\xefftypavif"))
    # Heads that two rules would take. The first rule in the order of the file wins.
    heads.append(("jpeg and avif", b"\xff\xd8\xff\xe0ftypavif"))
    heads.append(
        ("bmp and avif", b"BM\x00\x00ftypavif\x00\x00" + struct.pack("<I", 40))
    )
    heads.append(
        ("png and a bmp header", PNG_SIGNATURE + b"\x00" * 4 + struct.pack("<I", 40))
    )
    heads.append(("empty", b""))
    heads.append(("svg", b"<svg xmlns='http://www.w3.org/2000/svg'></svg>"))
    heads.append(("html", b"<!doctype html><html></html>"))
    heads.append(("shell", b"#!/bin/sh\necho hi\n"))
    heads.append(
        ("bm sentence", b"BM is the start of a sentence, not a bitmap file at all.")
    )
    heads.append(("riff wave", b"RIFF\x00\x00\x00\x00WAVEfmt "))
    heads.append(("heic", b"\x00\x00\x00\x1cftypheic" + b"\x00" * 8))
    heads.append(("png cut", b"\x89PNG"))
    heads.append(("gif cut", b"GIF9"))
    heads.append(("pdf", b"%PDF-1.7"))
    for number in range(300):
        length = rng.randint(0, 40)
        head = rng.randbytes(length)
        starts = rng.choice(
            [
                b"",
                b"",
                b"\x89PNG\r\n\x1a\n",
                b"\xff\xd8\xff",
                b"GIF8",
                b"RIFF",
                b"BM",
                b"\x00\x00\x00\x1cftyp",
            ]
        )
        heads.append((f"random head {number}", (starts + head)[:40]))
    return [sniff_case(note, head) for note, head in heads]


def main() -> None:
    parse = (
        record_shapes()
        + record_images()
        + record_base64()
        + record_limits()
        + record_real()
        + record_random()
    )
    sniff = record_sniff()
    print(f"parse: {len(parse)} cases, sniff: {len(sniff)} cases", file=sys.stderr)
    print(dict(sorted(OUTCOMES.items())), file=sys.stderr)
    limits = {
        "MAX_IMAGES": li.MAX_IMAGES,
        "MAX_IMAGE_BYTES": li.MAX_IMAGE_BYTES,
        "MAX_TOTAL_BYTES": li.MAX_TOTAL_BYTES,
    }
    write_vectors(
        "uploads_prompt_images", {"parse": parse, "sniff": sniff, "limits": limits}
    )


if __name__ == "__main__":
    main()
