"""Record vectors for the caps of `web::uploads::extract`, from `tests/test_upload_helpers_caps.py`.

The uploads slice recorded `extract_uploaded_images` over whole requests. This recorder adds the
literal calls of the 15 cases of that test file, so that each case has a lock that names it.

A case is a list of files of one request, in field order, and the three limits of the reader. The
files are mock objects, as in the test: a file holds its bytes and `read(n)` gives all of them.
`validate_uploaded_file` is wrapped, so that a case shows whether the reader called it. The log is
recorded as `[level, reason, number]`, as `uploads_extract.py` records it.

Sets:

- `cases`: the calls of the count, byte and per-file cases, and cases that show a limit skips a
  file and goes on (`continue`, not `break`).
- `constants`: the limits of the helper, the default of the validator, `MAX_IMAGE_COUNT` of the
  client script and `MAX_CONTENT_LENGTH` of the Flask app, read from the real objects.

Three cases of the file have no vector. `test_caps_use_continue_not_break` and
`test_file_read_call_has_size_argument` read the source of the function with `ast`, and
`test_max_content_length_does_not_drift_from_constant` reads the source of `web_ui.py`. The cases
`continue after a refused file` and `a file past the limit is read up to one byte more` below
record what those rules do.

Every input is the same on every run.
"""

from __future__ import annotations

import logging
import re
import struct
import sys
import zlib
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock

sys.path.insert(0, str(Path(__file__).parent))

from _uploads_blob import Blob
from _util import REPO, isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from uploads_extract import Ids, Log, event_of  # noqa: E402

from ai_intervention_agent.file_validator import FileValidator  # noqa: E402
from ai_intervention_agent.web_ui_routes import _upload_helpers as helpers  # noqa: E402

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def tiny_png() -> bytes:
    """The picture of the test: 1x1, grayscale, with the right checksum on every chunk."""

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    header = struct.pack(">IIBBBBB", 1, 1, 8, 0, 0, 0, 0)
    pixel = zlib.compress(b"\x00\x00", 9)
    return (
        PNG_MAGIC + chunk(b"IHDR", header) + chunk(b"IDAT", pixel) + chunk(b"IEND", b"")
    )


TINY = tiny_png()
MiB = 1024 * 1024


class Mock:
    """A file of a request: the bytes, and the call of the reader."""

    def __init__(
        self, field: str, filename: str, blob: Blob, content_type: str
    ) -> None:
        self.field = field
        self.filename = filename
        self.blob = blob
        self.content_type = content_type


def mock(
    field: str, filename: str, data: bytes | Blob, content_type: str = "image/png"
) -> Mock:
    return Mock(
        field, filename, Blob(data) if isinstance(data, bytes) else data, content_type
    )


def run(
    test: str, files: list[Mock], caps: dict[str, int] | None = None
) -> dict[str, Any]:
    """`extract_uploaded_images` on mock files, under the limits of the case."""
    limits = {
        "max_images": helpers.MAX_IMAGES_PER_REQUEST,
        "max_total_bytes": helpers.MAX_TOTAL_UPLOAD_BYTES,
        "max_file_bytes": helpers.MAX_FILE_SIZE_BYTES,
        **(caps or {}),
    }
    real = (
        helpers.MAX_IMAGES_PER_REQUEST,
        helpers.MAX_TOTAL_UPLOAD_BYTES,
        helpers.MAX_FILE_SIZE_BYTES,
        helpers.validate_uploaded_file,
    )
    calls: list[str] = []

    def spy(data: bytes, filename: str, mime: str | None) -> Any:
        calls.append(filename)
        return real[3](data, filename, mime)

    log = Log()
    request = MagicMock()
    request.files = {}
    for item in files:
        file = MagicMock()
        file.filename = item.filename
        file.content_type = item.content_type
        file.read.return_value = item.blob.data()
        request.files[item.field] = file
    try:
        helpers.MAX_IMAGES_PER_REQUEST = limits["max_images"]
        helpers.MAX_TOTAL_UPLOAD_BYTES = limits["max_total_bytes"]
        helpers.MAX_FILE_SIZE_BYTES = limits["max_file_bytes"]
        helpers.__dict__.update(validate_uploaded_file=spy, uuid=Ids(), logger=log)
        images = helpers.extract_uploaded_images(request)
    finally:
        (
            helpers.MAX_IMAGES_PER_REQUEST,
            helpers.MAX_TOTAL_UPLOAD_BYTES,
            helpers.MAX_FILE_SIZE_BYTES,
            helpers.validate_uploaded_file,
        ) = real
    return {
        "test": test,
        "caps": limits,
        "files": [
            {
                "field": item.field,
                "filename": item.filename,
                "content_type": item.content_type,
                "data": item.blob.spec(),
            }
            for item in files
        ],
        "out": {
            "filenames": [image["filename"] for image in images],
            "sizes": [image["size"] for image in images],
            "validate_calls": calls,
            "logs": [event_of(level, message) for level, message in log.records],
        },
    }


def record_cases() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    add = cases.append
    cap = helpers.MAX_IMAGES_PER_REQUEST

    add(
        run(
            "TestUploadHelperCountCap.test_at_cap_all_pass",
            [mock(f"image_{i}", f"a{i}.png", TINY) for i in range(cap)],
        )
    )
    add(
        run(
            "TestUploadHelperCountCap.test_over_cap_truncates",
            [mock(f"image_{i}", f"a{i}.png", TINY) for i in range(cap + 5)],
        )
    )
    add(
        run(
            "TestUploadHelperByteCap.test_byte_cap_truncates",
            [mock(f"image_{key}", f"{key}.png", TINY) for key in "abcd"],
            {"max_total_bytes": 2 * len(TINY)},
        )
    )
    add(
        run(
            "TestUploadHelperByteCap.test_byte_cap_rejects_file_that_would_cross_limit",
            [mock(f"image_{key}", f"{key}.png", TINY) for key in "ab"],
            {"max_total_bytes": 2 * len(TINY) - 1},
        )
    )
    add(
        run(
            "TestPerFileSizeCap.test_oversized_part_rejected_before_validate",
            [
                mock(
                    "image_0",
                    "evil.png",
                    Blob((0, helpers.MAX_FILE_SIZE_BYTES + 1)),
                )
            ],
        )
    )
    add(
        run(
            "TestPerFileSizeCap.test_at_max_file_size_passes_through",
            [mock("image_0", "boundary.png", Blob((0, helpers.MAX_FILE_SIZE_BYTES)))],
        )
    )

    # What the two source checks of the file protect.
    add(
        run(
            "TestUploadHelperBoundaryNotes.test_caps_use_continue_not_break: "
            "continue after a refused file",
            [
                mock("image_0", "a.png", TINY),
                mock("image_1", "b.png", TINY),
                mock("image_2", "c.png", PNG_MAGIC),
            ],
            {"max_total_bytes": len(TINY) + 10},
        )
    )
    add(
        run(
            "TestUploadHelperBoundaryNotes.test_caps_use_continue_not_break: "
            "continue after the count cap",
            [
                mock("image_0", "a.png", TINY),
                mock("image_1", "b.png", TINY),
                mock("image_2", "c.png", TINY),
                mock("image_3", "d.png", TINY),
            ],
            {"max_images": 2},
        )
    )
    add(
        run(
            "TestUploadHelperBoundaryNotes.test_caps_use_continue_not_break: "
            "continue after a file that fails the validator",
            [
                mock("image_0", "text.png", b"not an image"),
                mock("image_1", "b.png", TINY),
            ],
        )
    )
    add(
        run(
            "TestUploadHelperBoundaryNotes.test_caps_use_continue_not_break: "
            "continue after a file over the limit of one file",
            [
                mock(
                    "image_0",
                    "big.png",
                    Blob(PNG_MAGIC, (0, len(TINY) + 1 - len(PNG_MAGIC))),
                ),
                mock("image_1", "b.png", TINY),
            ],
            {"max_file_bytes": len(TINY)},
        )
    )
    add(
        run(
            "TestPerFileSizeCap.test_file_read_call_has_size_argument: "
            "a file of one byte past the limit is refused, one at the limit is not",
            [
                mock("image_0", "over.png", Blob(PNG_MAGIC, (0, 33 - len(PNG_MAGIC)))),
                mock("image_1", "at.png", Blob(PNG_MAGIC, (0, 32 - len(PNG_MAGIC)))),
            ],
            {"max_file_bytes": 32},
        )
    )
    return cases


def client_max_image_count() -> int:
    script = (
        REPO / "src" / "ai_intervention_agent" / "static" / "js" / "image-upload.js"
    )
    found = re.search(r"const\s+MAX_IMAGE_COUNT\s*=\s*(\d+)", script.read_text("utf-8"))
    assert found is not None, "image-upload.js must define MAX_IMAGE_COUNT"
    return int(found.group(1))


def max_content_length() -> int:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="smoke-r17.6", task_id="r17-6-cap", port=0)
    value = ui.app.config.get("MAX_CONTENT_LENGTH")
    assert isinstance(value, int)
    return value


def main() -> None:
    data = {
        "recorded_by": "tools/golden/vectors/images_caps.py",
        "from_tests": "tests/test_upload_helpers_caps.py",
        "constants": {
            "MAX_IMAGES_PER_REQUEST": helpers.MAX_IMAGES_PER_REQUEST,
            "MAX_TOTAL_UPLOAD_BYTES": helpers.MAX_TOTAL_UPLOAD_BYTES,
            "MAX_FILE_SIZE_BYTES": helpers.MAX_FILE_SIZE_BYTES,
            "validator_default": FileValidator().max_file_size,
            "client_max_image_count": client_max_image_count(),
            "max_content_length": max_content_length(),
            "tiny_png_len": len(TINY),
        },
        "cases": record_cases(),
    }
    path = write_vectors("images_caps", data)
    print(f"wrote {path}: {len(data['cases'])} cases", file=sys.stderr)


if __name__ == "__main__":
    main()
