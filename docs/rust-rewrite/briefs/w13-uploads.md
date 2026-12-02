# Brief W13: uploads and file validation

Slice name: `uploads`. Branch: `rust-rewrite-uploads`. Read `routes-common.md` too.

## Goal

Port what the submit routes use to read uploaded images and files: the multipart reader and its limits, and the validator that decides whether a file is a real image.

## Python to port

- `web_ui_routes/_upload_helpers.py` in full (`MAX_TOTAL_UPLOAD_BYTES`, `extract_uploaded_images`, `is_image_field`, the base64 and multipart paths, the per-file and total limits, the error shapes).
- `file_validator.py` in full (magic number sniffing, size and dimension checks, the malicious content checks, allowed types).
- `web_ui_routes/_request_body.py` only to see where it meets these (webcore ported it to `web/body.rs`; do not change it).
- The upload part of `web_ui.py` (`MAX_CONTENT_LENGTH`-like limits near `:110`).
- The tests under `tests/` that name these modules.

If `local_images.py` has parts that the MCP worker did not port and that the routes need (`parse_prompt_images`, which `web_ui_routes/task.py:22` imports), read `docs/rust-rewrite/api/mcp.md` if it exists and port only what is missing, in `web/uploads/prompt_images.rs`. Say so in your report.

## Rust modules you own

`crates/ai-intervention-agent/src/web/uploads/` (`validator.rs`, `multipart.rs`, `limits.rs`, and `prompt_images.rs` if needed). Public API: a function that takes the parsed request (content type and body bytes) and returns the list of validated images and the text fields, or the error with the same message and status as Python. Make the multipart parser a streaming one over the bounded body that `web::body` gives, and keep Werkzeug's quirks (field name rules, boundary handling, size limit errors).

## Details that need care

- Image sniffing: the formats and the order of the checks. Files with an image extension and other content. Truncated files. Polyglots. Zero byte files. Huge dimensions with a small file size (decompression bombs): do not decode the pixels in full if Python does not.
- Python's `imghdr`-like or Pillow-based checks: find what Python really uses (`file_validator.py`), and record vectors from the real functions. If Python calls Pillow, you cannot port Pillow: port the checks that decide pass or fail for the formats that the page lets users pick (PNG, JPEG, GIF, WebP, BMP, and so on, see `static/js/image-upload.js`), with vectors made from real image files plus mutated copies, and list every case where the two disagree under "Quirks".
- Error texts are in the i18n catalog or are literal strings. Keep them.

## Tests you must write

Vectors for the validator on a generated set of images and corrupted images (write a recorder that builds them with Pillow in the oracle venv, deterministic), vectors for the multipart reader (hand-built bodies with odd boundaries, headers, sizes), and unit tests of the limits.

## Out of scope

The routes that call this (`feedback` and `tasks-write`), prompt image embedding for MCP.
