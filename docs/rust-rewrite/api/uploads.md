# Uploads slice: API map

This page maps the Python upload code to its Rust port. The workers that port the submit routes and `POST /api/tasks` call this code from the tables below.

- Python: `file_validator.py`, `web_ui_routes/_upload_helpers.py`, the form reading that Flask 3.1 and Werkzeug 3.1.9 do for `request.form` and `request.files`, and `parse_prompt_images`, `sniff_image_mime` and three constants of `local_images.py`.
- Rust: `ai_intervention_agent::web::uploads` in `crates/ai-intervention-agent/src/web/uploads/`.
- Out of scope: the routes (`/api/submit`, `/api/tasks/<id>/submit`, `POST /api/tasks`), the 413 answer (`web::body`), and the rest of `local_images.py`. `api/local-images.md` maps the rest: the embedding of local images in an MCP prompt.

## Wiring

Python reads the body when a route first touches `request.files` or `request.form`. Rust has no request object that does this. A route reads the form once with `read_form` and asks the result.

```rust
use ai_intervention_agent::web::uploads::extract::extract_uploaded_images;
use ai_intervention_agent::web::uploads::form::FormConfig;
use ai_intervention_agent::web::uploads::reader::{FormBody, read_form};

// `content_length` is None for a chunked request.
let form = match read_form(body, content_type, content_length, &FormConfig::WEB_UI).await {
    Ok(FormBody::Form(form)) => form,
    // Not a form. The body is unread: the JSON branch reads it with `web::body`.
    Ok(FormBody::Other(body)) => return json_branch(body).await,
    Err(error) => return error.into_response(path, content_length, lang),
};
```

The calls that replace the Python lines of the two submit routes:

| Python | Rust |
| --- | --- |
| `request.files` as a truth value | `!form.files.is_empty()` |
| `request.form` as a truth value | `!form.form.is_empty()` |
| `len(request.files)`, `list(request.files.keys())` | `form.files.len()`, `form.files.names()` |
| `request.form.get("k", default)` | `form.form.get("k")`, the first value, and the caller applies the default |
| `request_holds_an_answer()` | `form.holds_an_answer()` |
| `extract_uploaded_images(request)` | `extract_uploaded_images(&form.files, false)` |
| `extract_uploaded_images(request, include_metadata=True)` | `extract_uploaded_images(&form.files, true)` |
| `parse_prompt_images(data.get("prompt_images"))` | `parse_prompt_images(value)`, with `&Value::Null` when the key is missing |

`FormBody::Other` is a body that is not a form. Python shows empty `request.form` and `request.files` for it, and the route goes on to the JSON branch. The body is not read yet. The 413 for a `Content-Length` over the limit has already been answered by `read_form`, whatever the content type is.

Three things can fail:

| Failure | Rust | Answer |
| --- | --- | --- |
| The request is over `MAX_CONTENT_LENGTH`, a text field is over `MAX_FORM_MEMORY_SIZE`, or the form has more than `MAX_FORM_PARTS` parts | `FormError::TooLarge` | `error.into_response(...)` gives the 413 of `web::body::request_too_large_response` |
| The client closed the connection before `Content-Length` bytes arrived | `FormError::Disconnected` | `error.into_response(...)` gives the 400 page of Werkzeug |
| A part has no `name` and the code reaches it | `NamelessField` from `holds_an_answer` and `extract_uploaded_images` | Python raises `AttributeError` and Flask answers 500. Answer 500 |

## What changes for a caller

1. Three calls replace one. Python helpers take the request and read the body behind the scenes. Rust reads once and passes the parts on, so the order of Python is visible in the route: the 413 first, then the answer check, then the text fields, then the images.
2. The body is a stream. `read_form` parses a multipart body as the pieces of the axum `Body` arrive, so the request is never held whole. Memory is the text fields and the kept files. A urlencoded body is read whole, up to `MAX_CONTENT_LENGTH`. `FormStream` is the same reader for a caller that feeds the pieces itself. `parse_form` reads a slice.
3. Files keep few bytes. With `FormConfig::WEB_UI` the reader keeps the bytes of the first file under each `image_*` name, up to `MAX_FILE_SIZE_BYTES + 1`. Other files keep their name, type and size. Python spools every file and the routes never read the others. A caller that needs every file sets `Retention::All`.
4. Limits are values. `FormConfig` holds the three limits of the request and what to keep. `UploadCaps` holds the limits of the image reader. `PromptLimits` holds those of `parse_prompt_images`. Each has a `WEB_UI` or `TASK` constant with the real values, and a function that takes the value for tests.
5. Errors are typed. See the table above and `InvalidMaxFileSize` for the validator.
6. Logs are `tracing` events in English. Each event of `extract_uploaded_images` has a `reason` field. The error and warning texts of the validator stay Chinese, because the Web UI shows them.
7. Time and randomness are arguments where a test needs them. `extract_uploaded_images_with` takes the source of identifiers. Nothing here reads a clock.

## `file_validator.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` events | `debug` when a file passes, `warn` when it fails. |
| `ImageTypeInfo` | `validator::ImageType { magic, extension, mime_type, description }` | The WebP `additional_check` is private. `has_additional_check()` says which entry has one. |
| `FileValidationResult` | `validator::FileValidationResult { valid, file_type, mime_type, extension, size, warnings, errors }` | `file_type`, `mime_type` and `extension` are `Some` when a magic number matched, and a valid result always has them. |
| `IMAGE_MAGIC_NUMBERS` | `validator::IMAGE_MAGIC_NUMBERS: [ImageType; 13]` | Same order. |
| `DANGEROUS_EXTENSIONS` | `validator::DANGEROUS_EXTENSIONS: [&str; 39]` | A set in Python. The array holds the same members. |
| `MALICIOUS_PATTERNS` | `validator::MALICIOUS_PATTERNS: [&str; 18]` | Same texts. They are compiled once with `regex::bytes`. |
| `FileValidator(max_file_size=10 MiB)` | `FileValidator::new(i64) -> Result<FileValidator, InvalidMaxFileSize>` and `FileValidator::default()` | A size that is not above zero fails with the text of the Python `ValueError`. `max_file_size()` reads the value. |
| `FileValidator.validate_file(file_data, filename, mime_type=None)` | `FileValidator::validate_file(Option<&[u8]>, &str, Option<&str>) -> FileValidationResult` | `None` data is a caller with nothing to check. The catch-all that turned an exception into an error entry is dropped, because nothing in the checks can fail on these types. |
| `_validate_basic_properties`, `_validate_magic_number`, `_validate_filename`, `_validate_mime_consistency`, `_scan_malicious_content` | private functions | |
| `_default_validator` | none | `validate_uploaded_file` builds `FileValidator::default()`. The value is `Copy` and holds one number. |
| `validate_uploaded_file(file_data, filename, mime_type=None)` | `validator::validate_uploaded_file(Option<&[u8]>, &str, Option<&str>)` | |
| `is_safe_image_file(file_data, filename)` | `validator::is_safe_image_file(&[u8], &str) -> bool` | |

## `web_ui_routes/_upload_helpers.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` events | `warn` once per request for each limit, `warn` for a file that fails and for files in other fields, `info` for warnings of the validator, `debug` for an image that is taken. |
| `IMAGE_FIELD_PREFIX` | `limits::IMAGE_FIELD_PREFIX` | `tasks::answer::IMAGE_FIELD_PREFIX` holds a copy. A test pins both. |
| `MAX_IMAGES_PER_REQUEST` | `limits::MAX_IMAGES_PER_REQUEST: usize` | 10. |
| `MAX_TOTAL_UPLOAD_BYTES` | `limits::MAX_TOTAL_UPLOAD_BYTES: u64` | 100 MiB. `web::body::MAX_TOTAL_UPLOAD_BYTES` holds a copy. A test pins both. |
| `MAX_FILE_SIZE_BYTES` | `limits::MAX_FILE_SIZE_BYTES: u64` | 10 MiB. A test pins it to `validator::DEFAULT_MAX_FILE_SIZE`. |
| `is_image_field(name)` | `limits::is_image_field(&str) -> bool` | |
| `extract_uploaded_images(request, include_metadata=False)` | `extract::extract_uploaded_images(&Files, bool) -> Result<Vec<UploadedImage>, NamelessField>` | It takes the files and not the request. `UploadedImage::to_json()` gives the Python dict with its key order. |
| the dict it returns | `extract::UploadedImage { filename, data, content_type, size, metadata }` and `extract::ImageMetadata { safe_filename, file_hash, validated_type, validation_warnings }` | `data` is base64. `metadata` is `Some` when `include_metadata` is true. |
| the module constants read at call time, which tests patch | `extract::extract_uploaded_images_with(&Files, bool, UploadCaps, &mut dyn FnMut() -> String)` | For tests: small limits and counted identifiers. `limits::UploadCaps::WEB_UI` holds the real limits. |
| `Path(name.replace("\\", "/")).name` | `extract::posix_file_name(&str) -> String` | The file name of the result. |
| the `try/except Exception` around each file | none | Nothing in that work fails on the types of Rust. |

## What Flask and Werkzeug do

These are not functions of the project. The port copies their behavior, so the table says where it lives.

| Python | Rust | Notes |
| --- | --- | --- |
| `request.form`, `request.files` (first use reads the body) | `reader::read_form`, `reader::parse_form`, `reader::FormStream` | `FormStream::{begin, wants_more, push, finish}`. `begin` answers `None` for a body that is not a form. |
| `ImmutableMultiDict` | `form::MultiDict<V>`, `form::Form`, `form::Files` | The first value of a name wins. Names are in the order of their first appearance. A part without a name has the key `None`. |
| `FileStorage` | `form::FilePart` | `filename()`, `content_type()`, `size()`, `is_present()` and `read(limit)`. A file is present when its name is not empty. |
| `ParsedForm` of a request | `form::ParsedForm { form, files }` | `holds_an_answer()` is `request_holds_an_answer()` of `_task_answer.py`. `tasks::answer::request_holds_an_answer` does the same on names and cannot see a nameless part. |
| `MAX_CONTENT_LENGTH`, `MAX_FORM_MEMORY_SIZE`, `MAX_FORM_PARTS` of the Flask config | `form::FormConfig::WEB_UI` | The values are those of `web::body`. A test pins them. |
| `MultiPartParser` and the sans-IO `MultipartDecoder` | `multipart::MultipartParser`, `multipart::Decoder` | Reads of 64 KiB, as Werkzeug reads. The memory limit depends on that size. |
| `parse_options_header` | `options::parse_options_header(Option<&str>) -> (String, Options)` | RFC 9110 parameters, RFC 2231 continuations and charsets. |
| `urllib.parse.parse_qsl` as Werkzeug calls it | `options::parse_qsl(&str) -> Vec<(String, String)>` | |
| the charsets Werkzeug decodes with | `options::Charset` | `ascii`, `us-ascii`, `utf-8` and `iso-8859-1`. |
| `RequestEntityTooLarge` | `reader::FormError::TooLarge` | |
| `ClientDisconnected` | `reader::FormError::Disconnected` | |
| the 413 and 400 answers | `FormError::into_response(path, content_length, lang)` | |

## `local_images.py`

`parse_prompt_images` and what it needs are here. The limits and the format check live in the neutral module `ai_intervention_agent::images`, because `mcp::local_images` reads images from the disk with the same rules. `prompt_images` re-exports them under their old names, so no caller changes. `PromptImage` is `aiia_types::PromptImage`, ported by the tasks slice. `api/local-images.md` maps the rest of the file.

| Python | Rust | Notes |
| --- | --- | --- |
| `MAX_IMAGES` | `prompt_images::MAX_IMAGES`, from `images::MAX_IMAGES` | 8 entries are looked at. |
| `MAX_IMAGE_BYTES` | `prompt_images::MAX_IMAGE_BYTES`, from `images::MAX_IMAGE_BYTES` | 8 MiB. |
| `MAX_TOTAL_BYTES` | `prompt_images::MAX_TOTAL_BYTES`, from `images::MAX_TOTAL_BYTES` | 16 MiB. |
| `sniff_image_mime(head)` | `prompt_images::sniff_image_mime(&[u8]) -> Option<&'static str>`, from `images::sniff_image_mime` | PNG, JPEG, GIF, WebP, BMP and AVIF. SVG is not one of them. |
| `_SNIFF_BYTES`, `_BMP_DIB_SIZES` | `images::SNIFF_BYTES` and a private constant of `images` | |
| `parse_prompt_images(raw)` | `prompt_images::parse_prompt_images(&Value) -> Vec<Option<PromptImage>>` | The result keeps the position of each entry. |
| the limits as module constants | `prompt_images::parse_prompt_images_with(&Value, PromptLimits)` | For tests. `PromptLimits::TASK` holds the real limits. |
| `_decode_prompt_image(item, remaining_total)` | private `decode_prompt_image` | |
| `base64.b64decode(text, validate=True)` | private `decode_strict` | A port of the loop of `binascii.a2b_base64(strict_mode=True)`. The `base64` crate has other rules for padding and for the last bits. |
| `normalize_image_dirs`, `DEFAULT_IMAGE_DIRS` | `config::dirs` | Ported by the config slice. |
| `Reason`, `SkippedImage`, `PreparedPrompt`, `image_url`, `has_image_candidates`, `file_uri_to_path`, `resolve_allowed_dirs`, `prepare_prompt_images`, `encode_prompt_images` and every private helper | `mcp::local_images` | The local images slice ported them. See `api/local-images.md`. |

## Behavior worth knowing

- `read_form` checks `Content-Length` before it looks at the content type. A request over `MAX_CONTENT_LENGTH` is a 413 for JSON, for forms and for a body with no type.
- A request with no content type, or an empty one, has no form. Only `multipart/form-data` and `application/x-www-form-urlencoded` are forms, in any case.
- A multipart form with no boundary, a boundary that is empty or not ASCII, a part with no `Content-Disposition`, a header that is not UTF-8, or a body that ends inside a part gives an empty form and no error.
- A body that ends before its `Content-Length` is a client that went away. The short body is processed first, so a 413 found in it comes before the 400. A chunked request has no length. It is read up to `MAX_CONTENT_LENGTH`, and a multipart form that reaches that limit is a 413. A urlencoded form that reaches it is cut without an error.
- A part is a file when its `Content-Disposition` has a `filename`, even an empty one. `extract_uploaded_images` skips a file with an empty name and does not log it.
- Only the first file of each `image_*` field is read. Later files under the same name are dropped without a word.
- A limit drops the file that does not fit and the loop goes on. A small file after a large one is taken. A file that fails the validator does not count toward the number of images.
- A file is read up to one byte past 10 MiB, which shows that it is too large without reading the rest.
- The name of an image is the last part of the path the client sent, with `\` read as `/`. Empty parts and `.` are dropped, and `..` stays.
- The type of an image is the one the validator detected. The type the client claims is used only when the validator names none, which does not happen for a valid file.
- `parse_prompt_images` ignores the type that the client claims. An entry that is not an object, has no text in `data`, is not strict base64, is not an image or is over a limit is `None`. The entries after the eighth are dropped and leave no `None`.
- Strict base64 refuses every character outside the standard alphabet, including a newline and the alphabet of URLs. It accepts any bits after the last character.

## Quirks

These are Python behaviors that the port keeps. Some look wrong. Each one is in a vector.

- A request over `MAX_CONTENT_LENGTH` is a 413 before anything else is looked at, even when it has no content type.
- A part with no `name` fails with `AttributeError` in `is_image_field`, and Flask answers 500. `holds_an_answer` fails only when no image field comes before the nameless part, because it stops at the first image field.
- A file with `filename=""` counts as a file in `request.files`, so `request.files` is true for a form whose only part is an empty file input.
- `request_holds_an_answer` looks at names and not at values. `feedback_text=` is an answer.
- A malformed multipart body gives an empty form and no error, and the parts that were read before the damage are lost.
- Whether a long preamble or a long run of part headers is a 413 depends on how the body is cut into reads of 64 KiB, because the decoder keeps its buffer until it finds a boundary or a blank line.
- A multipart form in a chunked request that has exactly the maximum length is a 413, even when the form is whole.
- `Path("a/..").name` is `..` and `Path("a/.").name` is `a`. A name made of slashes is empty.
- The validator names a JFIF file `JPEG图片` and not `JPEG图片 (JFIF)`, because the fast path for JPEG answers before the table. Six of the 13 magic numbers are never reached for the same reason.
- `b64decode(validate=True)` accepts `iVBORw0KGgp=` and `iVBORw0KGgo=` alike.
- The logs of Python are Chinese. The Rust events are English. Logs are not part of the wire contract.

## Tests and vectors

The behavior in this map is replayed against vectors that the Python code wrote. Re-record one with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run. The recorders share `_uploads_blob.py`, `_uploads_images.py` and `_uploads_wsgi.py`.

| Vector file | Recorder | Replay | What it holds |
| --- | --- | --- | --- |
| `uploads_validator.json.gz` | `uploads_validator.py` | `tests/vectors_uploads_validator.rs` | 2119 generated and damaged files, 3715 content scans over every window, 154 calls of `is_safe_image_file`, the tables, the limit errors, and 5 files that claim huge dimensions |
| `uploads_options.json.gz` | `uploads_options.py` | `tests/vectors_uploads_options.rs` | 4643 headers for `parse_options_header` and 2591 texts for `parse_qsl` |
| `uploads_multipart.json.gz` | `uploads_multipart.py` | `tests/vectors_uploads_multipart.rs` | 1678 forms sent through Flask: odd boundaries and headers, sizes at each limit, short bodies, resets, retention of bytes |
| `uploads_multipart_sweeps.json.gz` | `uploads_multipart.py` | `tests/vectors_uploads_multipart.rs` | 4626 cuts of a body into pieces of every size |
| `uploads_extract.json.gz` | `uploads_extract.py` | `tests/vectors_uploads_extract.rs` | 1551 requests through Flask, the answer check, the images and the events of the log, plus the constants, `is_image_field` and the file names |
| `uploads_prompt_images.json.gz` | `uploads_prompt_images.py` | `tests/vectors_uploads_prompt_images.rs` | 4368 values for `parse_prompt_images`, 2393 file heads for `sniff_image_mime` and the constants |

`tests/uploads_support/mod.rs` and `tests/uploads_forms/mod.rs` hold what the replays share. The recorders build the WSGI environ by hand the way the development server of Werkzeug builds it. A request with a `Content-Length` has no `wsgi.input_terminated`, and a chunked request has it. The test client of Werkzeug sets it for both, so it would hide the short-body 400 and the 413 at exactly the limit.
