"""Record how the MCP process turns a Web UI answer into content blocks.

Covers `server_config.py`: file size text, image type sniffing, one image, the option list
and the whole answer with its suffix. The answer comes from the Web UI as JSON, so every
field can have any type. The recorder keeps the Python text and the exception messages.
"""

from __future__ import annotations

import base64
import itertools
import random
from typing import Any
from unittest import mock

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import server_config as sc  # noqa: E402

PNG = b"\x89PNG\r\n\x1a\n" + bytes(range(40))
JPEG = b"\xff\xd8\xff\xe0" + bytes(range(40))
SAMPLES = {
    "png": PNG,
    "jpeg": JPEG,
    "gif87": b"GIF87a" + bytes(range(30)),
    "gif89": b"GIF89a" + bytes(range(30)),
    "bmp": b"BM" + bytes(range(30)),
    "bm_only": b"BM",
    "tiff_ii": b"II*\x00" + bytes(range(30)),
    "tiff_mm": b"MM\x00*" + bytes(range(30)),
    "ico": b"\x00\x00\x01\x00" + bytes(range(30)),
    "webp": b"RIFF\x10\x00\x00\x00WEBPVP8 " + bytes(range(30)),
    "riff_wave": b"RIFF\x10\x00\x00\x00WAVEfmt " + bytes(range(30)),
    "riff_short": b"RIFF\x10\x00\x00\x00WEB",
    "text": b"hello world, this is text",
    "empty": b"",
    "zeros": b"\x00" * 20,
    "long_png": PNG + bytes(range(256)) * 3,
}


def b64(raw: bytes) -> str:
    return base64.b64encode(raw).decode("ascii")


def mime_inputs(rng: random.Random) -> list[str]:
    out: list[str] = []
    for raw in SAMPLES.values():
        text = b64(raw)
        out += [
            text,
            text.rstrip("="),
            text + "=",
            text + "==",
            "\n".join(text[i : i + 8] for i in range(0, len(text), 8)),
            " " + text,
            text.replace("+", "-").replace("/", "_"),
            text[:1] + "!" + text[1:],
            text[:3],
            text[:2],
            text[:5],
            "=" + text,
            text[:4] + "=" + text[4:],
            text[:4] + "==" + text[4:],
            text[:6] + "=" + text[6:],
            text[:6] + "==" + text[6:],
            text[:2] + "=" * 3,
            text + "é",
            "é" + text,
            "\u3000" + text,
            "\r\n" + text,
            "\t" + text,
        ]
    out += [
        "",
        "=",
        "==",
        "===",
        "====",
        "A",
        "AA",
        "AAA",
        "AAAA",
        "AAAAA",
        "A=",
        "A==",
        "AA=",
        "AA==",
        "AAA=",
        "AAA==",
        "AAAA=",
    ]
    out += ["====AAAA", "AA==AA==", "AA=A", "AAA=A", "A A A A"]
    out += tricky_strings(31, 40, max_len=14)
    alphabet = (
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=-_ \n!.é"
    )
    for _ in range(300):
        out.append("".join(rng.choice(alphabet) for _ in range(rng.randint(0, 24))))
    out.append(b64(PNG) * 20)
    out.append("A" * 400)
    out.append("A" * 255 + "é" + "A" * 10)
    out.append("A" * 256 + "é")
    out.append(b64(PNG)[:250] + "!!!!" + b64(PNG)[250:])
    return out


def run(function: Any, *args: Any) -> dict[str, Any]:
    try:
        value = function(*args)
    except Exception as error:
        return {"error": str(error), "type": type(error).__name__}
    return {"ok": value}


def dump(block: Any) -> Any:
    if block is None or isinstance(block, str):
        return block
    return block.model_dump(by_alias=True, exclude_none=True, mode="json")


def process(image: Any, index: int) -> dict[str, Any]:
    try:
        content, text = sc._process_image(image, index)
    except Exception as error:
        return {"error": str(error), "type": type(error).__name__}
    return {"ok": [dump(content), text]}


SIZES: list[Any] = [
    0,
    1,
    1023,
    1024,
    1025,
    1280,
    1408,
    3072,
    10 * 1024 + 51,
    1024 * 1024 - 1,
    1024 * 1024,
    1024 * 1024 + 52429,
    5 * 1024 * 1024,
    10**12,
    2**53,
    2**63 - 1,
    -1,
    -5000,
    True,
    False,
    0.0,
    -0.0,
    0.5,
    12.5,
    1023.9,
    1024.0,
    1536.0,
    1e-5,
    1e16,
    1e22,
    1e300,
    123456789.123,
    None,
    "12",
    "",
    [],
    [1],
    {},
    {"a": 1},
]

VALID_DATA = b64(PNG)
IMAGE_DICTS: list[Any] = [
    {"data": VALID_DATA},
    {"data": VALID_DATA, "content_type": "image/png"},
    {"data": VALID_DATA, "content_type": "IMAGE/PNG; charset=x"},
    {"data": VALID_DATA, "content_type": "image/jpg"},
    {"data": VALID_DATA, "content_type": " image/webp "},
    {"data": VALID_DATA, "content_type": "text/plain"},
    {"data": VALID_DATA, "content_type": "application/octet-stream"},
    {"data": b64(JPEG), "content_type": "binary"},
    {"data": b64(SAMPLES["webp"]), "content_type": "x"},
    {"data": VALID_DATA, "mimeType": "image/gif"},
    {"data": VALID_DATA, "mime_type": "image/bmp"},
    {"data": VALID_DATA, "content_type": "", "mimeType": "image/gif"},
    {
        "data": VALID_DATA,
        "content_type": None,
        "mimeType": None,
        "mime_type": "image/avif",
    },
    {"data": VALID_DATA, "content_type": 5},
    {"data": VALID_DATA, "content_type": ["image/png"]},
    {"data": VALID_DATA, "content_type": {"a": 1}},
    {"data": VALID_DATA, "content_type": True},
    {"data": VALID_DATA, "content_type": 0},
    {"data": VALID_DATA, "content_type": 1.5},
    {"data": VALID_DATA, "content_type": "İMAGE/PNG"},
    {"data": VALID_DATA, "content_type": ";image/png"},
    {"data": "data:image/png;base64," + VALID_DATA},
    {"data": "  data:image/png;base64,  " + VALID_DATA + "  "},
    {"data": "data:image/webp;base64," + VALID_DATA, "content_type": "image/gif"},
    {"data": "data:;base64," + VALID_DATA},
    {"data": "data: ;base64," + VALID_DATA},
    {"data": "data:\t;base64," + VALID_DATA},
    {"data": "data: image/png ;base64," + VALID_DATA},
    {"data": "data:text/plain;base64," + b64(JPEG)},
    {"data": "data:image/svg+xml;charset=utf8;base64," + VALID_DATA},
    {"data": "data:a,b;base64," + VALID_DATA},
    {"data": "data:image/png," + VALID_DATA},
    {"data": "data:image/png;base64" + VALID_DATA},
    {"data": "DATA:image/png;base64," + VALID_DATA},
    {"data": " " + VALID_DATA + "\n"},
    {"data": ""},
    {"data": "   "},
    {"data": "\u3000"},
    {"data": None},
    {"data": 5},
    {"data": ["a"]},
    {"data": {"a": 1}},
    {"data": True},
    {},
    {"content_type": "image/png"},
    {"data": VALID_DATA, "filename": "a.png"},
    {"data": VALID_DATA, "filename": ""},
    {"data": VALID_DATA, "filename": None},
    {"data": VALID_DATA, "filename": 5},
    {"data": VALID_DATA, "filename": 1.5},
    {"data": VALID_DATA, "filename": True},
    {"data": VALID_DATA, "filename": ["a", 1, None]},
    {"data": VALID_DATA, "filename": {"a": "b", "c": [1]}},
    {"data": VALID_DATA, "filename": "文件 😀\n.png"},
    {"data": "AAAA", "size": 0},
    {"data": "é" * 8},
    {"data": "é" * 7 + "x"},
    {"data": "x" * 5},
    {"data": "x" * 4},
]
for _size in SIZES:
    IMAGE_DICTS.append({"data": VALID_DATA, "size": _size})


def suffix_configs() -> list[dict[str, Any]]:
    return [
        {"prompt_suffix": "\n请积极调用 interactive_feedback 工具", "presets": []},
        {"prompt_suffix": "", "presets": []},
        {"prompt_suffix": "\nSUFFIX", "presets": []},
        {
            "prompt_suffix": "\nDEFAULT",
            "presets": [
                {"phase": "verify", "label": "", "suffix": "\nVERIFY"},
                {"phase": "", "label": "Auth", "suffix": "\nAUTH"},
                {"phase": "review", "label": "DB", "suffix": ""},
            ],
        },
        {
            "prompt_suffix": "",
            "presets": [{"phase": "verify", "label": "", "suffix": "\nVERIFY"}],
        },
    ]


def make_config(setting: dict[str, Any]) -> Any:
    return sc.FeedbackConfig(
        timeout=600,
        auto_resubmit_timeout=240,
        resubmit_prompt="again",
        prompt_suffix=setting["prompt_suffix"],
        prompt_suffix_presets=setting["presets"],
    )


def answer_values(rng: random.Random) -> list[Any]:
    out: list[Any] = [{}, None, "x", 5, [], [{"user_input": "a"}], True]
    inputs: list[Any] = [
        "hi",
        "",
        None,
        0,
        5,
        1.5,
        True,
        False,
        [],
        ["a", "b"],
        {},
        {"a": 1},
        "  \n",
        "tail\n请积极调用 interactive_feedback 工具",
    ]
    for value in inputs:
        out.append({"user_input": value})
        out.append({"user_input": "", "interactive_feedback": value})
        out.append({"interactive_feedback": value})
    out.append({"user_input": "", "interactive_feedback": "legacy text"})
    out.append({"user_input": "typed", "interactive_feedback": "legacy text"})
    options: list[Any] = [
        ["A"],
        ["A", "B"],
        ["multi\nline", "x"],
        [1, None, True, 1.5, [1, "a"], {"k": "v"}, "s"],
        [],
        [None],
        "notalist",
        None,
        {"a": 1},
        5,
        [""],
        ["trail\n"],
    ]
    for value in options:
        out.append({"selected_options": value})
        out.append({"user_input": "typed", "selected_options": value})
    images: list[Any] = [
        [],
        [IMAGE_DICTS[0]],
        [IMAGE_DICTS[0], IMAGE_DICTS[1]],
        ["notadict", IMAGE_DICTS[0]],
        [None, 5, IMAGE_DICTS[2]],
        [IMAGE_DICTS[32], IMAGE_DICTS[0]],
        [{"data": VALID_DATA, "size": "bad"}, IMAGE_DICTS[0]],
        [{"data": VALID_DATA, "size": None}],
        [{"data": VALID_DATA, "size": 2048, "filename": "x.png"}],
        None,
        "abc",
        "",
        {"a": 1},
        {},
        5,
        0,
        1.5,
        True,
        False,
    ]
    for value in images:
        out.append({"images": value})
        out.append({"user_input": "typed", "selected_options": ["A"], "images": value})
    for _ in range(80):
        item: dict[str, Any] = {}
        if rng.random() < 0.7:
            item["user_input"] = rng.choice(inputs[:3] + inputs[9:])
        if rng.random() < 0.5:
            item["selected_options"] = rng.choice(options)
        if rng.random() < 0.5:
            item["images"] = rng.choice(images[:9])
        if rng.random() < 0.2:
            item["interactive_feedback"] = rng.choice(inputs[:4])
        out.append(item)
    return out


def main() -> None:
    rng = random.Random(23)
    sizes = [{"in": size, "out": run(sc._format_file_size, size)} for size in SIZES]
    mimes = [
        {"in": text, "out": sc._guess_mime_type_from_data(text)}
        for text in mime_inputs(rng)
    ]
    images = [{"in": image, "out": process(image, 0)} for image in IMAGE_DICTS]
    images += [{"in": IMAGE_DICTS[0], "index": 6, "out": process(IMAGE_DICTS[0], 6)}]

    lists: list[list[Any]] = [
        [],
        ["a"],
        ["a", "b"],
        ["multi\nline", "x"],
        ["", " "],
        ["\n"],
        ["a\r\nb", "c\n\nd"],
        ["中文", "😀\nx"],
    ]
    options = [{"in": item, "out": sc._options_one_per_line(item)} for item in lists]

    parsed = []
    for setting in suffix_configs():
        config = make_config(setting)
        answers = answer_values(rng)
        for answer, (phase, label) in itertools.product(
            answers, [(None, None), ("verify", None), (None, "Auth"), ("review", "DB")]
        ):
            if rng.random() < 0.55:
                continue
            with mock.patch.object(sc, "get_feedback_config", return_value=config):
                out = parse(answer, phase, label)
            parsed.append(
                {
                    "suffix": setting,
                    "answer": answer,
                    "loop_phase": phase,
                    "header_label": label,
                    "out": out,
                }
            )
    write_vectors(
        "mcp_response",
        {
            "sizes": sizes,
            "mimes": mimes,
            "images": images,
            "options": options,
            "parsed": parsed,
        },
    )


def parse(answer: Any, phase: Any, label: Any) -> dict[str, Any]:
    try:
        blocks = sc.parse_structured_response(
            answer, loop_phase=phase, header_label=label
        )
    except Exception as error:
        return {"error": str(error), "type": type(error).__name__}
    return {"ok": [dump(block) for block in blocks]}


if __name__ == "__main__":
    main()
