"""Record the literal inputs of the integration tests that call a function without a server.

`tests/test_integration.py` calls three pure functions with fixed values. The task asks for the
answer of the Python code to those exact values, so the recorder runs them and keeps what came
back. The other vectors of the MCP and upload slices draw many inputs at random, and a fixed
value of a test is not sure to be among them.

- `answers`: `parse_structured_response` for the two answers of the test.
- `inputs`: `validate_input` for a normal message and an empty one, each with an empty list.
- `files`: `validate_uploaded_file` for the smallest PNG with a zeroed header, and for the PNG,
  JPEG and WEBP bodies that the upload tests send.
"""

from __future__ import annotations

import base64
from typing import Any
from unittest import mock

from _util import isolate_config, write_vectors

isolate_config()

from mcp_response import dump, make_config, suffix_configs  # noqa: E402

from ai_intervention_agent import server_config as sc  # noqa: E402
from ai_intervention_agent.file_validator import validate_uploaded_file  # noqa: E402

# The PNG of the upload test, and the three bodies that the test builds by hand.
UPLOAD_PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
)
UPLOAD_JPEG = b"\xff\xd8\xff\xe0" + b"\x00" * 128
UPLOAD_WEBP = b"RIFF" + b"\x00\x00\x00\x00" + b"WEBP" + b"\x00" * 32
# The file of `test_file_validator_with_real_file`: a header, an `IHDR` chunk of zeros, an `IEND`.
REAL_PNG = (
    b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a"
    + b"\x00\x00\x00\x0d\x49\x48\x44\x52"
    + b"\x00" * 17
    + b"\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82"
)

ANSWERS: list[dict[str, Any]] = [
    {"user_input": "用户输入", "selected_options": ["选项1"], "images": []},
    {
        "user_input": "带图片",
        "selected_options": [],
        "images": [{"data": "base64data", "mimeType": "image/png"}],
    },
]


def parse(answer: dict[str, Any]) -> dict[str, Any]:
    # The first suffix setting is the default one, which is what the test ran with.
    config = make_config(suffix_configs()[0])
    with mock.patch.object(sc, "get_feedback_config", return_value=config):
        try:
            blocks = sc.parse_structured_response(answer)
        except Exception as error:
            return {"error": str(error), "type": type(error).__name__}
    return {"ok": [dump(block) for block in blocks]}


def clean(prompt: str, options: list[str]) -> dict[str, Any]:
    try:
        result = sc.validate_input(prompt, options)
    except Exception as error:
        return {"error": str(error), "type": type(error).__name__}
    return {"ok": list(result)}


def verdict(content: bytes, filename: str, mime: str | None) -> dict[str, Any]:
    result = validate_uploaded_file(content, filename, mime)
    return {
        key: result[key]
        for key in (
            "valid",
            "file_type",
            "mime_type",
            "extension",
            "size",
            "warnings",
            "errors",
        )
    }


def main() -> None:
    answers = [
        {"suffix": suffix_configs()[0], "answer": answer, "out": parse(answer)}
        for answer in ANSWERS
    ]
    inputs = [
        {"prompt": prompt, "options": [], "out": clean(prompt, [])}
        for prompt in ("正常输入", "")
    ]
    files = []
    for note, content, filename, mime in (
        ("zeroed header, no type given", REAL_PNG, "real.png", None),
        ("png of the upload test", UPLOAD_PNG, "test.png", "image/png"),
        ("jpeg of the upload test", UPLOAD_JPEG, "test.jpg", "image/jpeg"),
        ("webp of the upload test", UPLOAD_WEBP, "test.webp", "image/webp"),
    ):
        files.append(
            {
                "note": note,
                "data": base64.b64encode(content).decode("ascii"),
                "filename": filename,
                "mime": mime,
                "out": verdict(content, filename, mime),
            }
        )
    write_vectors(
        "gap_system_integration",
        {"answers": answers, "inputs": inputs, "files": files},
    )


if __name__ == "__main__":
    main()
