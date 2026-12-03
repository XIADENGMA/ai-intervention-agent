"""Record vectors for `web::uploads::validator` from the inputs of `tests/test_file_validator.py`.

The uploads slice recorded the validator over generated inputs. This recorder adds the literal
inputs of the 40 cases of that test file, one case for each test, so that every case has a lock
that names it. A case holds the call and the whole answer of the Python baseline. A replay that
compares the whole answer is stricter than the assertions of the test.

Sets:

- `cases`: `FileValidator(max_file_size).validate_file(data, name, declared_mime)`.
- `construct`: `FileValidator(n)` for a size that is not positive.
- `convenience`: `validate_uploaded_file` and `is_safe_image_file`.
- `characters`: a name that holds one character, for every ASCII character and a few others. It
  shows which characters make the special-characters warning, and that NUL is not one of them.
- `lengths`: names of 253 to 257 characters, in ASCII and in two-byte and three-byte characters.
  The test uses 304 characters, so only these cases pin the edge at 255 and show that the count is
  of characters, not of bytes.
- `tables`: `_DANGEROUS_CHARS`, which the tests read.

Two cases of the file have no vector:

- `TestValidateFileException.test_internal_exception_returns_error` patches a private method so
  that it raises, and checks the catch-all of `validate_file`.
- `TestAdditionalCheckException.test_additional_check_raises` replaces the magic table by one
  entry whose check raises, and checks that the entry is skipped.

The Rust validator has no catch-all and no check that can raise. See the decision row of this
slice.

A file is a list of parts, so that a file of a few hundred kilobytes costs a few bytes: a string is
base64 of bytes, and `["fill", byte, count]` repeats one byte.
"""

from __future__ import annotations

import logging
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _uploads_blob import Blob
from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from ai_intervention_agent.file_validator import (  # noqa: E402
    FileValidator,
    is_safe_image_file,
    validate_uploaded_file,
)

PNG_MAGIC = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a"
PNG_100 = PNG_MAGIC + b"\x00" * 100
WINDOW = 64 * 1024

TESTS = "tests/test_file_validator.py"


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
    test: str,
    data: Blob | bytes | None,
    filename: str,
    mime: str | None = None,
    max_file_size: int | None = None,
) -> dict[str, Any]:
    blob = Blob(data) if isinstance(data, bytes) else data
    payload = None if blob is None else blob.data()
    validator = (
        FileValidator() if max_file_size is None else FileValidator(max_file_size)
    )
    return {
        "test": test,
        "data": None if blob is None else blob.spec(),
        "filename": filename,
        "mime": mime,
        "max_file_size": max_file_size,
        "out": result_of(validator.validate_file(payload, filename, mime)),
    }


def record_cases() -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    add = cases.append

    # TestMagicNumberValidation
    add(case("TestMagicNumberValidation.test_png_detection", PNG_100, "test.png"))
    add(
        case(
            "TestMagicNumberValidation.test_jpeg_detection",
            b"\xff\xd8\xff\xe0" + b"\x00" * 100,
            "test.jpg",
        )
    )
    add(
        case(
            "TestMagicNumberValidation.test_gif_detection",
            b"\x47\x49\x46\x38\x39\x61" + b"\x00" * 100,
            "test.gif",
        )
    )
    add(
        case(
            "TestMagicNumberValidation.test_unknown_format",
            b"\x00\x01\x02\x03" + b"\x00" * 100,
            "test.bin",
        )
    )

    # TestMaliciousContentScan
    add(
        case(
            "TestMaliciousContentScan.test_javascript_detection",
            PNG_MAGIC + b"<script>alert('xss')</script>",
            "test.png",
        )
    )
    add(
        case(
            "TestMaliciousContentScan.test_malicious_payload_after_64kb_detected",
            Blob(
                PNG_MAGIC,
                (ord("A"), 70 * 1024),
                b"<script>alert('xss')</script>",
            ),
            "test.png",
        )
    )
    add(
        case(
            "TestMaliciousContentScan.test_php_detection",
            PNG_MAGIC + b"<?php system('ls'); ?>",
            "test.png",
        )
    )
    add(
        case(
            "TestMaliciousContentScan.test_clean_file",
            PNG_MAGIC + b"normal image data here" * 100,
            "test.png",
        )
    )

    # TestFilenameValidation
    add(
        case(
            "TestFilenameValidation.test_path_traversal", PNG_100, "../../../etc/passwd"
        )
    )
    add(
        case(
            "TestFilenameValidation.test_backslash_path", PNG_100, "..\\..\\etc\\passwd"
        )
    )
    add(case("TestFilenameValidation.test_dangerous_extension", PNG_100, "test.exe"))
    add(case("TestFilenameValidation.test_hidden_file", PNG_100, ".hidden.png"))
    add(
        case(
            "TestFilenameValidation.test_special_characters",
            PNG_100,
            "test<script>.png",
        )
    )
    add(case("TestFilenameValidation.test_empty_filename", PNG_100, ""))
    add(case("TestFilenameValidation.test_long_filename", PNG_100, "a" * 300 + ".png"))
    add(
        case(
            "TestFilenameValidation.test_nul_byte_in_filename_is_error",
            PNG_100,
            "image.png\x00.exe",
        )
    )
    add(
        case(
            "TestFilenameValidation.test_nul_byte_at_start",
            PNG_100,
            "\x00image.png",
        )
    )
    add(
        case(
            "TestFilenameValidation.test_nul_byte_not_in_dangerous_chars_set",
            PNG_100,
            "a\x00b.png",
        )
    )

    # TestFileSizeValidation
    add(case("TestFileSizeValidation.test_empty_file", b"", "test.png"))
    add(
        case(
            "TestFileSizeValidation.test_oversized_file",
            PNG_MAGIC + b"\x00" * 2000,
            "test.png",
            max_file_size=1000,
        )
    )

    # TestMimeConsistency
    add(
        case(
            "TestMimeConsistency.test_consistent_mime",
            PNG_100,
            "test.png",
            "image/png",
        )
    )
    add(
        case(
            "TestMimeConsistency.test_inconsistent_mime",
            PNG_100,
            "test.png",
            "image/jpeg",
        )
    )

    # TestConvenienceFunctions: the same call, through `convenience` below.
    add(
        case(
            "TestConvenienceFunctions.test_validate_uploaded_file", PNG_100, "test.png"
        )
    )

    # TestEdgeCases
    add(case("TestEdgeCases.test_none_file_data", None, "test.png"))
    add(case("TestEdgeCases.test_whitespace_only_filename", PNG_100, "   "))

    # TestFileValidatorBoundary
    add(
        case(
            "TestFileValidatorBoundary.test_unicode_filename",
            PNG_100,
            "测试文件_日本語_🎉.png",
        )
    )
    add(case("TestFileValidatorBoundary.test_very_small_file", PNG_MAGIC, "tiny.png"))
    add(
        case(
            "TestFileValidatorBoundary.test_filename_with_multiple_dots",
            PNG_100,
            "file.name.with.many.dots.png",
        )
    )
    add(
        case(
            "TestFileValidatorBoundary.test_bmp_format",
            b"\x42\x4d" + b"\x00" * 100,
            "test.bmp",
        )
    )

    # TestAdditionalCheckReturnsFalse
    add(
        case(
            "TestAdditionalCheckReturnsFalse.test_additional_check_false_skips_format",
            b"\x52\x49\x46\x46" + b"\x00" * 4 + b"NOTW" + b"\x00" * 100,
            "test.webp",
        )
    )

    # TestFilenameDotAndDoubleDot
    add(case("TestFilenameDotAndDoubleDot.test_filename_dot", PNG_100, "."))
    add(case("TestFilenameDotAndDoubleDot.test_filename_double_dot", PNG_100, ".."))

    # TestMimeConsistencyNoDetectedType
    add(
        case(
            "TestMimeConsistencyNoDetectedType.test_mime_check_skipped_when_no_detection",
            b"\x00\x01\x02\x03" + b"\x00" * 100,
            "test.bin",
            "image/png",
        )
    )

    # TestLargeFileMiddleSampling
    add(
        case(
            "TestLargeFileMiddleSampling.test_malicious_payload_in_middle",
            Blob(
                PNG_MAGIC,
                (ord("A"), WINDOW),
                b"<script>alert('xss')</script>",
                (ord("A"), WINDOW),
            ),
            "big.png",
        )
    )
    add(
        case(
            "TestLargeFileMiddleSampling.test_clean_large_file_passes",
            Blob(PNG_MAGIC, (0, 150 * 1024)),
            "clean_large.png",
        )
    )
    return cases


def record_construct() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    for test, size in (
        ("TestEdgeCases.test_invalid_max_file_size", 0),
        ("neighbour: a negative size", -1),
        ("neighbour: the smallest size", 1),
    ):
        try:
            FileValidator(size)
        except ValueError as error:
            out.append({"test": test, "size": size, "error": str(error)})
        else:
            out.append({"test": test, "size": size, "error": None})
    return out


def record_convenience() -> list[dict[str, Any]]:
    malicious = PNG_MAGIC + b"<script>alert('xss')</script>"
    out: list[dict[str, Any]] = []
    for test, data, name in (
        ("TestConvenienceFunctions.test_is_safe_image_file", PNG_100, "test.png"),
        (
            "TestConvenienceFunctions.test_is_safe_image_file_unsafe",
            malicious,
            "test.png",
        ),
    ):
        out.append(
            {
                "test": test,
                "data": Blob(data).spec(),
                "filename": name,
                "safe": is_safe_image_file(data, name),
                "out": result_of(validate_uploaded_file(data, name)),
            }
        )
    return out


def record_characters() -> list[dict[str, Any]]:
    """A name of one character between letters, for the ASCII range and a few more."""
    out: list[dict[str, Any]] = []
    points = [*range(0x80), 0x85, 0xA0, 0x2028, 0x3000, 0xFF1C, 0x1F389]
    for point in points:
        name = f"a{chr(point)}b.png"
        out.append(
            {
                "name": name,
                "out": result_of(validate_uploaded_file(PNG_100, name)),
            }
        )
    return out


def record_lengths() -> list[dict[str, Any]]:
    """Names around the limit of 255 characters, made of letters of 1, 2 and 3 bytes."""
    out: list[dict[str, Any]] = []
    for letter in ("a", "\u00e9", "\u3042"):
        for chars in (253, 254, 255, 256, 257):
            name = letter * (chars - 4) + ".png"
            assert len(name) == chars
            out.append(
                {
                    "name": name,
                    "chars": chars,
                    "out": result_of(validate_uploaded_file(PNG_100, name)),
                }
            )
    return out


def main() -> None:
    data = {
        "recorded_by": "tools/golden/vectors/images_validator_cases.py",
        "from_tests": TESTS,
        "cases": record_cases(),
        "construct": record_construct(),
        "convenience": record_convenience(),
        "characters": record_characters(),
        "lengths": record_lengths(),
        "tables": {"dangerous_chars": sorted(FileValidator._DANGEROUS_CHARS)},
    }
    path = write_vectors("images_validator_cases", data)
    print(
        f"wrote {path}: {len(data['cases'])} cases, {len(data['characters'])} characters",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
