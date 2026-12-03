# Local images slice: API map

This page maps the Python code that reads the local images of a prompt, and the request for the folders of the client, to its Rust port. The MCP server calls this code from the places in the Wiring section.

- Python: `local_images.py` (all of it except `parse_prompt_images`, which `api/uploads.md` covers) and the parts of `server_feedback.py` that ask for the roots, run the image step and post the task.
- Rust: `ai_intervention_agent::mcp::local_images` in `crates/ai-intervention-agent/src/mcp/local_images/`, `mcp::roots`, `mcp::backchannel`, the neutral module `ai_intervention_agent::images`, and the glue in `mcp::feedback`, `mcp::rpc` and `mcp::server`.
- Out of scope: the Web UI routes that serve `/api/tasks/<task_id>/images/<n>`, `NewTaskNotifier`, `WebUiProvider`, and the rest of the MCP server (see `api/mcp.md`).

## Wiring

`serve_stdio` builds one reader and hands it to the feedback service. Tests that read no image pass `PassThrough`.

```rust
use std::sync::Arc;

use ai_intervention_agent::mcp::local_images::{DiskImages, LocalImages};

let images: Arc<dyn LocalImages> = Arc::new(DiskImages::new());
```

A tool call runs these steps in `FeedbackService::prepare_local_images`. A failure of any step leaves the prompt as written.

1. `has_candidates(message)` is `"![" in prompt or "<img" in prompt.lower()`. When it is false nothing else runs, and the client is not asked for roots.
2. `has_directories(setting)` is false when `feedback.local_image_dirs` names no folder. The setting comes from the configuration snapshot of the call. Nothing else runs then.
3. `CallPeer::client_roots()` asks the client for `roots/list` under `Timings::client_roots` (3 s). No capability, an error answer, a closed input and a time-out all give an empty list.
4. `LocalImages::prepare(setting, roots, message, task_id)` runs on a blocking thread under `Timings::local_images` (20 s). An `ImageFailure`, a panic and a time-out leave the prompt as written and log a warning with the Chinese text of Python. A job that runs out of time is not stopped. Python cannot stop its thread either.
5. The task is posted with the new prompt, and with `prompt_images` as the last key when an image was read. The post waits `Timings::post_with_images` (15 s) with images and `Timings::post` (5 s) without.
6. The notifier is told the message as the author wrote it, and not the rewritten prompt.

`DiskImages::with_places(Arc<dyn Places>)` takes the working directory, the home and the temporary folders from a value, for tests. `ProcessPlaces` is the real one. `Disk` and `RealDisk` do the same for the file system calls of `read_image`.

### The `roots/list` request

`BackChannel` holds what the server asked the client on one connection. `roots::list(&back, &out)` is the whole request. It has no deadline. The caller drops the future when it has waited long enough.

- `initialize` calls `BackChannel::declare_roots` with whether `capabilities.roots` is an object. `{}` counts and `null` does not. A client that did not declare roots is never asked.
- The request is `{"jsonrpc":"2.0","id":N,"method":"roots/list"}`. Ids count up from 1 on the connection, as in the SDK. They live in a table of their own, so they cannot collide with the ids of the requests that the client sends.
- An answer finds its request by id. A string id that spells an integer finds it too. An answer that nobody waits for is dropped.
- A result gives the roots. Each address is normalized as pydantic does (`roots::normalize_file_url`) and read with `paths::file_uri_to_path`. One flaw in the list loses every root. A root that is not a local `file:` address loses only itself.
- An error answer and the end of the input give an empty list and send nothing more.
- A caller that gives up sends `{"method":"notifications/cancelled","params":{"requestId":N,"reason":"caller cancelled"}}`, unless the input has ended. The SDK fails the request with a closed connection then and sends no cancel.
- `rpc::parse_line` tells a request, a notification, an answer and a line to ignore apart the way the SDK does. Each of the four models scores the fields that fit. The best score wins and the first model wins a tie.

## What changes for a caller

1. A test that builds `FeedbackParts` or `Assembly` passes `PassThrough` or its own `LocalImages`. The server binary passes `DiskImages::new()`.
2. `Timings` has four new fields: `client_roots`, `local_images`, `post` and `post_with_images`. A literal needs them or `..Timings::default()`.
3. `CallPeer` has a new method, `client_roots`. `NoPeer` is a peer with no roots, for a call that has no connection.
4. `web::uploads::prompt_images` re-exports the limits and `sniff_image_mime` from `crate::images`. Nothing that imports them there changes.
5. The scenario runner can play a client that declares roots and answers `roots/list`, and it can write files from base64. See Tests and vectors.

## `local_images.py`

### Constants

| Python | Rust | Notes |
| --- | --- | --- |
| `DEFAULT_IMAGE_DIRS`, `normalize_image_dirs` | `config::dirs::{DEFAULT_IMAGE_DIRS, normalize_image_dirs}` | Ported by the config slice. `AUTO_TOKEN` is `auto`. |
| `MAX_IMAGES`, `MAX_IMAGE_BYTES`, `MAX_TOTAL_BYTES` | `images::{MAX_IMAGES, MAX_IMAGE_BYTES, MAX_TOTAL_BYTES}` | 8, 8 MiB and 16 MiB. |
| `_SNIFF_BYTES`, `_BMP_DIB_SIZES` | `images::SNIFF_BYTES`, private `BMP_DIB_SIZES` | 32 bytes. |
| `_MAX_REFS_SCANNED` | `scan::MAX_REFS_SCANNED` | 256 references of each syntax are looked at. |
| `_MAX_ALT_CHARS`, `_MAX_DEST_CHARS`, `_MAX_TITLE_CHARS`, `_MAX_IMG_TAG_CHARS`, `_MAX_PLACEHOLDER_REF_CHARS` | private constants of `scan.rs`, and `paths::MAX_DEST_CHARS` | 300, 2048, 300, 4096 and 120 characters. |
| `_EXTENSIONS` | private `read::EXTENSIONS` | `.png .jpg .jpeg .gif .webp .bmp .avif`. |
| `_ASCII_PUNCTUATION`, `_ATTRIBUTE_NAME_STOP`, `_UNQUOTED_VALUE_STOP` | private constants of `scan.rs` | |
| `_WHITESPACE` | `text::is_blank` | Space, tab, carriage return and line feed. |

### Patterns

The port has no regular expression engine. Python's `re` and the `regex` crate differ on `\w`, on `re.IGNORECASE` and on the cost of a scan. Each pattern is a scanner over code points. A test compares each scanner with Python on recorded texts, and `text.rs` compares the character rules on every code point.

| Python | Rust |
| --- | --- |
| `_IMG_TAG_RE` | `scan::tag_at` and private `next_tag` |
| `_SRC_ATTR_RE` | `scan::find_src` and private `src_at` |
| `_SCHEME_RE`, `_DRIVE_RE` | private `paths::has_scheme` and `paths::has_drive` |
| `_WINDOWS_URI_DRIVE_RE` | inside `paths::file_uri_text` |
| `_FENCE_RE` | private `scan::fence_match` |
| `_BACKTICK_RUN_RE` | inside private `scan::inline_code_spans` |
| `_PARAGRAPH_BREAK_RE` | private `scan::paragraph_breaks` |
| `_PLACEHOLDER_UNSAFE_RE` | inside `scan::placeholder` |
| `_ALT_CONTROL_RE`, `_ALT_ESCAPE_RE` | inside `scan::markdown_image`, with private `is_control` |

### Types

| Python | Rust | Notes |
| --- | --- | --- |
| `Reason` | `local_images::Reason` | `Reason::text()` is `Reason.value`. Variants: `Outside`, `NotFound`, `NotImage`, `TooLarge`, `TooMany`, `Unreadable`. |
| `PromptImage` | `aiia_types::PromptImage` | Ported by the tasks slice. |
| `SkippedImage` | `local_images::SkippedImage { reference, reason }` | |
| `PreparedPrompt` | `local_images::PreparedPrompt { prompt, images, skipped }` | `images` holds the JSON that `POST /api/tasks` takes. `prepare::Prepared` holds the same result with the bytes of each `PromptImage`. |
| `_Ref` | `scan::Ref { full_start, full_end, dest_start, dest_end, dest, markdown }` | Positions count code points. |
| `_Skip` | `Err(Reason)` | The exception becomes the error side of a `Result`. |
| the work failing as a whole | `local_images::ImageFailure` | Python lets the exception through, and the caller logs it. |

### Functions

| Python | Rust | Notes |
| --- | --- | --- |
| `has_image_candidates(prompt)` | `scan::has_image_candidates(&str) -> bool`, and `LocalImages::has_candidates` | A test checks the ASCII comparison against `str.lower()` for every code point. |
| `sniff_image_mime(head)` | `images::sniff_image_mime(&[u8]) -> Option<&'static str>` | |
| `image_url(task_id, index)` | `encode::image_url(&str, usize) -> String` | The task id is quoted with `safe=""`. |
| `encode_prompt_images(images)` | `encode::encode_prompt_images(&[PromptImage]) -> Vec<Value>` | `mime_type` and standard base64 `data`. |
| `file_uri_to_path(uri)` | `paths::file_uri_to_path(&str) -> Option<PathBuf>`, `paths::file_uri_text(&str, Platform) -> Option<String>` | The second takes the platform, so a test can run the Windows rules anywhere. |
| `_realpath(path)` | `paths::real_path(&Path) -> Option<PathBuf>` | Unix: the algorithm of `posixpath.realpath`. Windows: an approximation. See the differences. |
| `_is_inside(path, root)` | `paths::is_inside(&Path, &Path) -> bool` | By name or by file identity, over the path and its parents. |
| `_temp_dirs()` | `Places::temp_dirs()` | The temporary folder of the process, then `/tmp` off Windows. |
| `resolve_allowed_dirs(setting, client_roots, cwd=, home=)` | `paths::resolve_allowed_dirs(&Value, &[PathBuf], &dyn Places) -> Result<Vec<PathBuf>, NoTempDir>` | `Places` holds `cwd`, `home` and `temp_dirs`. |
| `_code_ranges(text)` | `scan::code_ranges(&[char]) -> Vec<(usize, usize)>` | Linear. See Behavior worth knowing. |
| `_inline_code_spans`, `_in_code`, `_skip_whitespace`, `_unescape_markdown`, `_match_markdown_image`, `_is_escaped` | private functions of `scan.rs` | `match_markdown_image` is split in three: `angle_destination`, `bare_destination` and `finish_markdown_image`. |
| `_find_refs(text)` | `scan::find_refs(&str) -> Vec<Ref>` | |
| `_html_attribute(tag, wanted)` | `scan::html_attribute(&[char], &str) -> String` | |
| `_markdown_image(tag, url)` | `scan::markdown_image(&[char], &str) -> String` | |
| `_placeholder(ref, reason)` | `scan::placeholder(&Ref, Reason) -> String` | |
| `_spellings(text)`, `_local_spellings(dest)` | `paths::spellings`, `paths::local_spellings` | |
| `_candidate_paths(spelling, roots)` | private `paths::candidate_paths` | It takes the home as an argument. |
| `_locate(spellings, roots)` | `paths::locate(&[String], &[PathBuf], Option<&Path>) -> Result<PathBuf, Reason>` | |
| `_read_image(real, remaining_total)` | `read::read_image(&Path, u64, &dyn Disk) -> Result<PromptImage, Reason>` | `Disk` holds `open`, `fstat`, `real_path`, `stat` and `read`. A test swaps it to change the file between two calls. |
| `prepare_prompt_images(prompt, task_id, roots)` | `prepare::prepare_prompt_images(&str, &str, &[PathBuf], Option<&Path>, &dyn Disk) -> Prepared` | |
| `_decode_prompt_image`, `parse_prompt_images` | `web::uploads::prompt_images` | See `api/uploads.md`. |

### What Python's standard library does here

| Python | Rust | Notes |
| --- | --- | --- |
| `urllib.parse.unquote`, `quote` | `text::{unquote, quote}` | A run of escapes is decoded as a whole, as UTF-8 with replacement. |
| `html.unescape`, `html.escape` | `html::{unescape, escape}` | The table of 2231 names is `html5_table.rs`, generated from Python 3.13 by `tools/golden/gen_py_tables.py`. |
| `urllib.parse.urlsplit` as `file_uri_to_path` uses it | `web::urlsplit::urlsplit` | Ported by an earlier slice. The local images code only imports it. |
| `os.path.normcase` | `paths::normcase` | |
| `Path.samefile` | private `paths::same_file` | |
| `Path.suffix` | `read::suffix` | |
| `tempfile.gettempdir()` | private `places::gettempdir` | It tries the variables `TMPDIR`, `TEMP` and `TMP`, the usual folders and the working directory. It writes a probe file in each, as `tempfile` does, and it keeps the first answer for the life of the process. |
| `\w`, `re.IGNORECASE` | `text::{is_word, folds_to}` | The Unicode tables are those of Python 3.13. `i` stands for the two letters `ı` and `İ` and `s` for `ſ`. |

## `file_uri_to_path`

Only a host that is empty or exactly `localhost` is local. The test is case sensitive. A percent escape is decoded after the URI is split, so `%2F` becomes a separator.

| URI | posix | nt |
| --- | --- | --- |
| `file:///tmp/a.png` | `/tmp/a.png` | `\tmp\a.png` |
| `file:///C:/dir/a.png` | `/C:/dir/a.png` | `C:\dir\a.png` |
| `file://localhost/tmp/a.png` | `/tmp/a.png` | `\tmp\a.png` |
| `file:/tmp/a.png` | `/tmp/a.png` | `\tmp\a.png` |
| `FILE:///tmp/a.png` | `/tmp/a.png` | `\tmp\a.png` |
| `file:///tmp/a%20b.png` | `/tmp/a b.png` | `\tmp\a b.png` |
| `file:///tmp/a%2Fb.png` | `/tmp/a/b.png` | `\tmp\a\b.png` |
| `file:///tmp/a%5Cb.png` | `/tmp/a\b.png` | `\tmp\a\b.png` |
| `file://host/share/a.png` | none | none |
| `file://LOCALHOST/tmp/a.png` | none | none |
| `file://127.0.0.1/tmp/a.png` | none | none |
| `file:///` | `/` | `\` |

## `server_feedback.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `_CLIENT_ROOTS_TIMEOUT_S` | `Timings::client_roots` | 3 s. |
| `_LOCAL_IMAGES_TIMEOUT_S` | `Timings::local_images` | 20 s. |
| `_PROMPT_IMAGES_POST_TIMEOUT_S` and the literal `5` | `Timings::post_with_images` and `Timings::post` | 15 s with images, 5 s without. |
| `_client_roots(ctx)` | `CallPeer::client_roots`, `roots::list`, `roots::roots_from_result`, `roots::normalize_file_url` | The time-out is the caller's. `RpcPeer` is the peer of a connection. `NoPeer` is the one without a context. |
| `_read_local_images(setting, client_roots, message, task_id)` | `LocalImages::prepare`, implemented by `DiskImages` | |
| `_prepare_local_images(ctx, message, task_id)` | private `FeedbackService::prepare_local_images` | |
| the connection state that `ServerSession` keeps | `backchannel::BackChannel` | `declare_roots`, `roots_declared`, `register`, `resolve`, `forget`, `is_closed` and `close`. |
| the classes of `mcp.types` that sort a line | `rpc::parse_line`, `rpc::Incoming` | |
| `ClientCapabilities.roots` of `initialize` | `requests::declares_roots`, `pyerror::check_lax_bool` | `roots.listChanged` is read as pydantic reads a boolean in lax mode. |

## Behavior worth knowing

- A prompt is looked at only when it holds `![` or `<img` in any letter case. Nothing else runs for other prompts, and the client is not asked for roots.
- `"auto"` in any letter case expands once to the roots of the client, the working directory when the client sent none, and the temporary folders. The working directory stands in only when it is neither a filesystem root nor the home. Any other entry is a folder with `~` expanded, read from the working directory when it is relative. A folder that does not exist, a filesystem root and a repeat are dropped.
- A reference is a Markdown image (`![alt](dest "title")`, with a destination in angle brackets or bare with balanced parentheses) or an `<img>` tag with a `src`. Neither counts inside a code span or a fenced block, or after a backslash. An image in reference style (`![a][b]`) is not looked at. When two references overlap, the first one wins.
- A destination is local unless it has a scheme other than `file`, starts with `#` or starts with `//`. A drive letter such as `C:/x.png` is a path and not a scheme. A `file:` address with another host is a local reference with no path, and it is refused as `outside`.
- The spellings tried are the text as written, the text without its `?` query and `#` fragment, and the percent-decoded form of each. `~`, `~/` and `~\` mean the home. Another `~name` gives no path. A relative path is tried under each allowed folder in order.
- The reason is `outside` when every path that exists leads out of the allowed folders and none leads to a missing file inside them. A path that leads out and does not exist is `outside` too. Otherwise the reason is `not found`.
- A file is read when its suffix is one of the seven, it opens without following a link and without blocking, it is a regular file, its size fits the smaller of 8 MiB and what is left of 16 MiB, and the path still resolves to the same file after the open. The reader takes at most one byte more than the limit, so a file that grew is `too large`. The MIME type comes from the first bytes and not from the suffix.
- Two references to one file share one image. The key is the resolved path. The ninth different image is refused as `too many`. A refused file uses none of the budget.
- A Markdown image keeps its text and its title, and only the destination changes to `/api/tasks/<task_id>/images/<n>`. A tag becomes a Markdown image with the `alt` text of the tag and nothing else of it. The label is cut at 300 characters, and the characters that could end it are escaped.
- A reference that is refused becomes `` 🖼️ *(image not shown: <reason>) `<ref>`* ``. For a tag the same words are plain text and HTML escaped. The reference shows at most 120 characters and ends in `…` when cut.
- At most 256 references of each syntax are looked at. Those after the limit stay as written.
- The scan is linear. Runs of backticks, unmatched openers and tags that never end do not make it read the same text again. A test scans 8 MB of such input and must finish in 5 s.
- `prompt_images` goes last in the payload and only when an image was read.

## Quirks

These are Python behaviors that the port keeps. Some look wrong. Each one is in a vector or in a test.

- `file://LOCALHOST/x.png` is remote and `file://localhost/x.png` is local.
- `%2F` in a `file:` address is a separator, and on Windows `%5C` is one as well.
- A file whose suffix is `.png` and whose bytes are JPEG is read as `image/jpeg`.
- A link inside an allowed folder that leads out reads as `not found` when another allowed folder could hold the name, and as `outside` when none could.
- A reference to a path outside every allowed folder is `outside` even when the file does not exist.
- A relative reference is tried under every allowed folder. The first folder that has the file wins.
- `.svg` is not an image here, even if it is a file under an allowed folder. It is refused as `not a png, jpg, gif, webp, bmp or avif image`.
- A failure of the whole image step, such as a system without a temporary folder, sends the prompt as written. The text of the warning is the one Python writes: `本地图片处理失败，提示词按原文发送: FileNotFoundError: [Errno 2] No usable temporary directory found in [...]`.
- A root that is not a `file:` address, a root with a host that is not local, and a root with a `NUL` byte are dropped, and the other roots of the same answer stay. One malformed entry in the list drops them all.
- An `initialize` that declares `roots: {"listChanged": "yes"}` passes, and one that declares `"listChanged": 2` fails with the pydantic error for a boolean.

## Differences that remain

Each of these is a difference between Python and Rust that this slice could not remove.

- The ids `-0` and the integers beyond 64 bits are not answered. `serde_json` reads `-0` as `-0.0` and a big integer as a float, so the line is not a request. Python answers both. The fix is the feature `arbitrary_precision` of `serde_json`, which changes every number of the workspace. It belongs to the base. The effect shows in one more place: the error text for `roots.listChanged` prints a big integer as a float.
- The other members of `ClientCapabilities` (`sampling`, `elicitation`, `tasks`, `extensions`) are not validated at `initialize`, as in the base. Python rejects a malformed one. The checks of `experimental` were already in the base. This slice added those of `roots`, because `roots` decides whether the server asks.
- The sessionless protocol of 2026-07-28 is not spoken. Python raises when it tries to send a server request there, and it falls back to no roots. The Rust server never gets that far. One Python test has no Rust test for this reason.
- Python reads the configuration at the moment of the call and can find it unreadable. Rust reads a typed snapshot that was valid when it was loaded, so the state does not exist. One Python test has no Rust test for this reason.
- `paths::real_path` for Windows is an approximation. The system resolves the longest part that exists and the rest is appended as written. It is not tested on Windows. The same holds for `same_file` off Unix. The Windows text rules of `file_uri_to_path` and of paths are tested through the platform argument on 1772 URIs and 1552 paths.
- `O_CLOEXEC` is set, but no test can observe it. Reading a descriptor flag needs `unsafe`, which the workspace denies. The Python test checks the flag by name.
- The tests make a named pipe with the `mkfifo` command, for the same reason.
- Python logs a debug line when the roots request fails, and it logs the traceback of an image failure. Rust logs neither. The line of the warning is the same. The ring behind the info resource keeps warnings and errors only, so no resource shows the difference.
- The 180 Python tests that run the five renderers of the Web UI draw a picture with JavaScript. Rust checks the Markdown that they are given, on the same 4056 tags. The renderers belong to the Web UI.
- The `url` crate is 2.5.9 here and pydantic-core embeds 2.5.8. The two read `file://host/C:/x` differently, and `normalize_file_url` removes the host of a drive path to give the result of 2.5.8. The answers are the same today. A new version of `url` can change other cases, and the roots vector would show it.

## Python tests and the Rust tests that cover them

There are 493 Python tests that belong to this slice, in 8 files. Seven files are named for local images and hold 492 tests. One more test sits in `test_docs_say_what_the_code_does.py`. 462 have Rust tests, listed below. 29 belong to the Web UI routes and the task model, which other slices port. 2 have no Rust test, and the differences above say why. The counts are those of `pytest --collect-only`, so a parametrized test counts once for each case.

`test_local_images_routes_r726.py` (29) is not listed. It drives `GET /api/tasks/<id>/images/<n>`, `POST /api/tasks` and the task model. The uploads map covers `parse_prompt_images`, and the route workers own the rest.

Other Python tests name `local_image_dirs`, `prompt_images` or local images and test other code. `test_reset_feedback_config_endpoint.py` tests the route that resets the feedback section. `test_vscode_webview_local_images_r726.py` and `test_vscode_webview_protocol_relative_url_r741.py` test the JavaScript of the VS Code webview. `test_files_need_an_image_field_to_count_r1071.py`, `test_every_key_a_route_reads_is_documented_r1092.py`, `test_feat_task_model_openapi_field_exposure_r368.py` and `test_openapi_describes_what_the_routes_return_r1091.py` test routes, the task model and the OpenAPI document. They belong to the slices that port those parts.

### `test_local_images_r726.py` (159)

| Python tests | Count | Rust tests |
| --- | --- | --- |
| the format is named from the first bytes (8 formats, 10 refusals) | 18 | `vectors_uploads_prompt_images::the_format_is_named_from_the_first_bytes_as_python_names_it`, `vectors_local_images_prepare::prompts_in_the_small_tree_match_python`. 2393 heads in the uploads vector. The tree holds files whose bytes disagree with the extension. |
| the address of an image quotes the task id | 1 | `vectors_local_images_text::image_addresses_match_python`, `encode::an_address_escapes_the_task_id_and_a_payload_is_standard_base64` |
| the setting is a bounded list of strings | 6 | `vectors_config_prompts::directory_lists_match_python`, `local_images_setting::the_config_model_normalises_the_setting`. 354 values of `normalize_image_dirs` in the config vector. |
| `parse_prompt_images` takes what it can and keeps positions | 11 | `vectors_uploads_prompt_images::entries_are_taken_as_python_takes_them`, `vectors_uploads_prompt_images::the_constants_are_those_of_python`. Uploads slice. 4368 values. |
| an encoded image is read back by the parser | 1 | `encode::what_is_encoded_is_read_back_by_the_parser_of_the_routes`, `vectors_local_images_prepare::encoded_images_match_python` |
| which folders are allowed (auto, roots, working directory, `/tmp`, links, files) | 12 | `vectors_local_images_paths::allowed_folders_match_python`, `local_images_places::auto_always_includes_slash_tmp_and_the_temporary_folder`, `local_images_places::the_client_roots_come_before_the_temporary_folders`, `local_images_places::the_temporary_folders_are_the_one_of_the_process_and_slash_tmp`. 712 settings over two trees with fixed places. |
| nothing is readable without allowed folders | 1 | `vectors_local_images_prepare::prompts_in_the_small_tree_match_python`, `local_images_disk::a_setting_that_names_no_folder_switches_the_feature_off` |
| file URIs, `~` paths, UNC and remote hosts | 21 | `vectors_local_images_uri::file_uris_match_python_on_both_platforms`, `vectors_local_images_uri::the_text_of_a_path_matches_python_on_both_platforms`, `paths::a_uri_is_local_with_no_host_or_with_localhost`, `paths::a_windows_path_is_read_as_python_reads_it`, `vectors_local_images_scan::local_spellings_match_python`. 1772 URIs and 1552 paths, each on both platforms through the platform argument. |
| relative paths, `..`, links and a name that stays inside or leaves | 14 | `vectors_local_images_paths::real_paths_match_python`, `vectors_local_images_paths::containment_matches_python`, `vectors_local_images_prepare::prompts_in_the_small_tree_match_python`. The small tree holds 18 links, among them loops, chains and a link to a folder. |
| the file system decides what is the same folder | 2 | `local_images_races::the_file_system_decides_what_counts_as_the_same_folder`, `local_images_races::a_folder_and_its_ancestors_are_told_apart` |
| what is read: size limits, total, repeats, count, extension, bytes | 12 | `vectors_local_images_prepare::prompts_in_the_small_tree_match_python`, `vectors_local_images_prepare::prompts_in_the_big_tree_match_python`, `read::the_suffix_is_the_last_dot_unless_it_starts_or_ends_the_name`. The big tree holds files at 8 MiB and at the 16 MiB total. |
| a named pipe is never opened | 1 | `local_images_races::a_fifo_named_in_a_prompt_does_not_stall_the_scan`, `vectors_local_images_prepare::prompts_in_the_small_tree_match_python` |
| the file is checked again after it is opened | 7 | `local_images_races::a_reference_that_changes_under_the_reader_is_refused`, `local_images_races::the_reader_returns_what_the_file_holds`, `local_images_races::a_path_that_now_resolves_elsewhere_is_refused_even_for_the_same_file`, `local_images_races::a_path_that_cannot_be_resolved_again_is_refused`, `local_images_races::a_file_replaced_while_it_is_open_is_refused`, `local_images_races::a_special_file_is_refused_before_anything_is_read`, `local_images_races::a_file_that_grows_after_it_was_measured_is_refused` |
| the file is opened with `O_NOFOLLOW`, `O_NONBLOCK` and `O_CLOEXEC` | 1 | `local_images_races::a_link_is_not_followed`. `O_CLOEXEC` cannot be observed. See the differences. |
| a pipe handed to the reader is refused without blocking | 1 | `local_images_races::a_fifo_handed_to_the_reader_is_refused_without_blocking` |
| images in code spans and fences are left alone | 14 | `vectors_local_images_scan::code_ranges_match_python`, `vectors_local_images_scan::references_match_python`, `vectors_local_images_fuzz::grammar_prompts_match_python`, `vectors_local_images_prepare::prompts_in_the_small_tree_match_python`. 1766 prompts for the ranges and the references. |
| titles, alt text, escapes, remote links, odd destinations, the limit of 256 | 19 | `vectors_local_images_scan::references_match_python`, `vectors_local_images_scan::spellings_of_a_destination_match_python`, `vectors_local_images_text::candidates_match_python`, `vectors_local_images_fuzz::soups_of_reference_characters_match_python`, `vectors_local_images_prepare::prompts_in_the_small_tree_match_python` |
| an image is read and the prompt is rewritten, numbered and shared | 5 | `vectors_local_images_prepare::prompts_in_the_small_tree_match_python`, `vectors_local_images_prepare::encoded_images_match_python`, `local_images_disk::an_image_inside_a_client_root_is_attached_and_the_prompt_rewritten` |
| an `<img>` tag becomes a Markdown image | 7 | `vectors_local_images_scan::attributes_of_a_tag_match_python`, `vectors_local_images_scan::the_image_that_stands_for_a_tag_matches_python`, `vectors_local_images_text::unescape_and_escape_match_python`, `vectors_local_images_text::numeric_references_match_python_for_every_number`, `html::names_numbers_and_the_longest_prefix_are_read_as_python_reads_them`. 5008 attribute reads and 1502 images of tags. The table of references is generated from Python. |
| the placeholder for a reference that was not read | 3 | `vectors_local_images_scan::placeholders_match_python`, `vectors_local_images_prepare::prompts_in_the_small_tree_match_python` |
| scanning hostile input takes linear time | 1 | `local_images_hostile::hostile_prompts_are_scanned_in_one_pass_and_answered_as_python_answers`, `local_images_hostile::an_image_behind_eight_megabytes_of_runs_is_still_found` |
| random input never raises and unresolved text is unchanged | 1 | `vectors_local_images_fuzz::grammar_prompts_match_python`, `vectors_local_images_fuzz::changed_prompts_match_python`, `vectors_local_images_fuzz::soups_of_reference_characters_match_python`. 8430 prompts. Python draws them once, with a seed, and Rust replays them. |

### `test_local_images_mcp_r726.py` (31)

| Python tests | Count | Rust tests |
| --- | --- | --- |
| without a context there are no roots | 1 | `mcp_local_images_flow::a_call_with_no_connection_has_no_roots_and_still_reads_the_images_of_the_setting`. `NoPeer` is the Rust call with no connection. |
| a client without the roots capability is never asked | 1 | `roots::no_request_leaves_when_the_client_declared_no_roots`, scenario `mcp_call_local_images_no_roots` |
| the capability check asks for roots support | 1 | `vectors_local_images_roots::the_capabilities_decide_whether_the_server_asks`. 75 capability objects. |
| the roots are asked for with a `roots/list` request | 1 | `roots::the_answer_of_the_client_is_the_list`, `backchannel::identifiers_count_up_from_one_and_an_answer_finds_its_request`, `vectors_local_images_roots::an_identifier_finds_its_request_like_in_the_sdk`, scenario `mcp_call_local_images_roots` |
| the declared roots are returned as local paths | 1 | `vectors_local_images_roots::the_roots_of_an_answer_match_python`, `roots::an_address_is_normalized_and_only_file_urls_pass`. 1286 answers. |
| roots that are not local paths are dropped | 1 | `roots::one_flaw_loses_every_root_and_a_remote_root_loses_only_itself`, `vectors_local_images_roots::the_roots_of_an_answer_match_python` |
| a failing roots request gives no roots (an error answer, a closed input) | 2 | `roots::an_error_answer_and_a_closed_connection_give_no_roots_and_no_cancel`, `vectors_local_images_roots::a_failure_gives_no_roots_and_sends_nothing_more`, scenario `mcp_call_local_images_roots_error`, scenario `mcp_call_local_images_input_closed` |
| a client that never answers does not hang the tool | 1 | `roots::a_call_that_gives_up_cancels_its_request`, `mcp_local_images_flow::a_client_that_never_answers_roots_list_does_not_hold_the_call`, scenario `mcp_call_local_images_roots_silent` |
| a real client hands over its roots, or has none | 2 | `mcp_real_client::python_client_roots_decide_which_relative_images_are_read`, `mcp_real_client::rmcp_client_that_lists_a_root_gets_its_relative_image_read`. The Python test drives the Python server. These drive both servers with the official client and with rmcp. |
| the 2026-07-28 protocol has no server request, so no roots | 1 | The Rust server does not speak that protocol. See the differences. |
| a prompt with no image link does no work at all | 1 | `mcp_local_images_flow::a_prompt_without_images_asks_nothing_and_reads_nothing`, `local_images_disk::a_prompt_is_looked_at_only_when_it_may_hold_an_image` |
| remote images alone leave the prompt untouched | 1 | `vectors_local_images_prepare::prompts_in_the_small_tree_match_python`, `vectors_local_images_text::candidates_match_python` |
| the feature can be switched off | 1 | `mcp_local_images_flow::a_setting_that_names_no_folder_asks_nothing_and_reads_nothing`, `local_images_disk::a_setting_that_names_no_folder_switches_the_feature_off` |
| an image inside a client root is attached and the prompt rewritten | 1 | `local_images_disk::an_image_inside_a_client_root_is_attached_and_the_prompt_rewritten`, scenario `mcp_call_local_images_roots` |
| the default setting hands the client roots to the resolver | 1 | `local_images_disk::the_default_setting_hands_the_client_roots_to_the_resolver`, `mcp_local_images_flow::the_roots_of_the_client_reach_the_job` |
| a file outside the allowed folders is not read | 1 | `local_images_disk::a_file_outside_the_allowed_folders_is_not_read`, scenario `mcp_call_local_images_temp` |
| a malformed setting falls back to the default | 4 | `local_images_disk::a_setting_that_is_no_list_means_the_default`, `mcp_local_images_flow::the_setting_of_the_configuration_reaches_the_job` |
| a failure in the work leaves the prompt as written | 1 | `mcp_local_images_flow::an_image_job_that_fails_sends_the_prompt_as_written_and_the_task_ends`, `mcp_local_images_flow::an_image_job_that_panics_is_a_failure_like_any_other`, `local_images_disk::a_missing_temporary_folder_fails_the_whole_step_with_the_words_of_python` |
| a configuration that cannot be read leaves the prompt as written | 1 | Rust reads a typed snapshot that cannot fail. See the differences. |
| slow file access cannot stall the tool call | 1 | `mcp_local_images_flow::an_image_job_that_runs_out_of_time_does_not_hold_the_call`, `mcp_local_images_flow::a_call_cancelled_during_the_image_job_leaves_nothing_open` |
| the task carries the images and the rewritten prompt | 1 | `mcp_local_images_flow::an_image_that_was_read_travels_with_the_task`, scenario `mcp_call_local_images_roots`, scenario `mcp_call_local_images_temp` |
| a task with no images keeps the payload of before | 1 | `mcp_local_images_flow::a_task_without_images_is_given_the_short_time_to_be_posted`, scenario `mcp_call_local_images_no_roots`. Every other scenario of `contract/mcp/` posts a task without images and compares the body. |
| a prompt whose images were all refused sends no images and the short time | 1 | `mcp_local_images_flow::a_task_without_images_is_given_the_short_time_to_be_posted`, `mcp_local_images_flow::a_task_with_images_is_given_longer_to_be_posted`, scenario `mcp_call_local_images_no_roots` |
| the notification shows the text the author wrote | 1 | `mcp_local_images_flow::the_notifier_is_told_the_prompt_as_the_author_wrote_it` |
| the tool works when the client has no context | 1 | `mcp_local_images_flow::a_call_with_no_connection_has_no_roots_and_still_reads_the_images_of_the_setting` |
| the tool description states the limits the code enforces | 1 | `local_images_setting::the_tool_description_names_all_three_limits`, `read::the_tool_description_names_every_format_that_is_read`, `mcp_server::the_listings_hold_the_captured_entries`, scenario `mcp_tools_list` |

### `test_local_images_config_r726.py` (21)

| Python tests | Count | Rust tests |
| --- | --- | --- |
| the config model normalises the setting | 7 | `local_images_setting::the_config_model_normalises_the_setting` |
| the default list is not shared between instances | 1 | `local_images_setting::the_default_list_is_not_shared_between_instances` |
| the list is capped like every directory setting | 1 | `local_images_setting::the_list_is_capped_like_every_directory_setting` |
| images and skills read their folder lists the same way | 9 | `local_images_setting::images_and_skills_read_their_folder_lists_the_same_way` |
| the shipped default file declares the setting | 1 | `local_images_setting::the_shipped_default_file_declares_the_setting_with_the_default` |
| the configuration guide states the limits | 2 | `local_images_setting::the_configuration_guide_states_the_limits_the_code_enforces` |

### `test_image_limits_said_as_enforced_r991.py` (3)

| Python tests | Count | Rust tests |
| --- | --- | --- |
| the three limits are whole megabytes and the tool description and the docs name them | 3 | `local_images_setting::the_three_limits_are_whole_megabytes`, `local_images_setting::the_tool_description_names_all_three_limits`, `local_images_setting::the_tool_docs_name_all_three_limits` |

### `test_local_image_code_spans_stay_linear_r1122.py` (23)

| Python tests | Count | Rust tests |
| --- | --- | --- |
| the spans are those of the simple scan, and move by the offset | 5 | `scan::every_text_of_up_to_fourteen_characters_has_the_spans_of_the_simple_scan`, `scan::random_texts_with_runs_of_several_lengths_have_the_spans_of_the_simple_scan`, `scan::the_spans_move_by_the_offset` |
| known texts have the spans that Python found | 14 | `scan::known_texts_have_the_spans_that_python_found`, `vectors_local_images_scan::code_ranges_match_python` |
| the cost stays small on hostile paragraphs | 4 | `scan::runs_of_every_length_do_not_make_the_scan_quadratic`, `scan::the_same_holds_when_the_partner_comes_late`, `scan::unmatched_openers_in_front_of_a_long_tail_do_not_read_the_tail_again`, `local_images_hostile::an_image_behind_eight_megabytes_of_runs_is_still_found` |

### `test_html_image_becomes_a_markdown_image_r1062.py` (226)

| Python tests | Count | Rust tests |
| --- | --- | --- |
| a tag is replaced as a whole | 22 | `vectors_local_images_tags::a_tag_is_replaced_as_a_whole_the_way_python_replaces_it`, `vectors_local_images_scan::the_image_that_stands_for_a_tag_matches_python`. 4056 tags in the vector. |
| the label cannot leave its brackets | 9 | `vectors_local_images_tags::the_label_cannot_get_out_of_its_brackets_and_is_cut_as_python_cuts_it`, `vectors_local_images_tags::four_thousand_tags_with_junk_in_them_come_out_as_python_wrote_them` |
| a hostile tag is read in one pass | 9 | `local_images_hostile::hostile_prompts_are_scanned_in_one_pass_and_answered_as_python_answers`. The vector holds 8 tags and 256 copies of each. |
| five renderers draw the picture | 180 | `vectors_local_images_tags::the_messages_that_the_renderers_draw_come_out_as_python_wrote_them`. Rust checks the Markdown that the renderers are given. The renderers are the JavaScript of the Web UI. |
| the docs say what happens to a tag | 6 | `local_images_setting::the_docs_say_what_happens_to_an_html_tag` |

### `test_docs_say_what_the_code_does.py` (1)

| Python tests | Count | Rust tests |
| --- | --- | --- |
| the texts name the scan limit and the tag size: the first 256 references are rewritten and the next ones stay, a tag of 4096 characters matches and one of 4097 does not | 1 | `vectors_local_images_scan::references_match_python` (prompts with 255, 256, 257 and 300 references, and tags with 4095, 4096 and 4097 spaces), `vectors_local_images_prepare::prompts_in_the_small_tree_match_python` (256 refused references and one more). The sentences of the docstrings have no Rust form. |

## Tests and vectors

Re-record a vector with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run. The recorders share `_local_images_tree.py` and `_local_images_prompts.py`, which build the trees of files and the prompts.

| Vector file | Recorder | Replay | What it holds |
| --- | --- | --- | --- |
| `local_images_text.json.gz` | `local_images_text.py` | `tests/vectors_local_images_text.rs` | 625 texts for the candidate check, 880 task ids for `image_url`, 4063 for `unquote`, 13764 for `html.unescape`, 213 for `html.escape`, the sets of code points that the patterns match (eight sets, as ranges over all code points) and every numeric reference that is not plain `chr(N)` |
| `local_images_scan.json.gz` | `local_images_scan.py` | `tests/vectors_local_images_scan.rs` | 1766 prompts for the code ranges and the references, 5008 attribute reads, 1502 images of tags, 1001 placeholders, 237 spellings |
| `local_images_scan_fuzz.json.gz` | `local_images_scan_fuzz.py` | `tests/vectors_local_images_fuzz.rs` | 8430 prompts drawn once with a seed: 3353 from a grammar, 1165 changed, 3912 soups of reference characters. 270 KB |
| `local_images_uri.json.gz` | `local_images_uri.py` | `tests/vectors_local_images_uri.rs` | 1772 URIs and 1552 path texts, each on both platforms |
| `local_images_paths.json` | `local_images_paths.py` | `tests/vectors_local_images_paths.rs` | two trees of files and links, 95 real paths, 41 containment checks, 712 settings for the allowed folders |
| `local_images_prepare.json.gz` | `local_images_prepare.py` | `tests/vectors_local_images_prepare.rs` | a small tree and a big tree with files at the limits, 1487 prompts, 15 encoded results |
| `local_images_tags.json.gz` | `local_images_tags.py` | `tests/vectors_local_images_tags.rs` | 4056 tags, the messages of the renderers, the labels and the cut |
| `local_images_hostile.json.gz` | `local_images_hostile.py` | `tests/local_images_hostile.rs` | 27 hostile prompts with their answers |
| `local_images_roots.json.gz` | `local_images_roots.py` | `tests/vectors_local_images_roots.rs` | 1286 answers to `roots/list`, 75 capability objects, 4 failures, 3501 input lines and 73 identifiers |

The MCP scenarios replay against the Python server and the Rust binary, and they compare the lines on the wire. `cargo xtask contract mcp-verify` runs them. The runner plays a client that declares roots, answers `roots/list` as the scenario says (`client: {roots, roots_answer}`) and writes files from base64 (`blobs`).

| Scenario | What it pins |
| --- | --- |
| `mcp_call_local_images_temp` | An image in the temporary folder is attached. One outside every folder is not. |
| `mcp_call_local_images_roots` | The client declares a root and answers with it. A relative image under it is attached. |
| `mcp_call_local_images_roots_silent` | A client that never answers. The call waits 3 s, sends `notifications/cancelled` and goes on. |
| `mcp_call_local_images_roots_error` | An error answer gives no roots and no cancel. |
| `mcp_call_local_images_no_roots` | A client that declares no roots is never asked. |
| `mcp_call_local_images_input_closed` | The input ends while the request waits. Nothing more is sent. |
| `mcp_initialize_roots_flag` | 15 `initialize` calls with a `roots.listChanged` of every kind, and the pydantic error of each bad one. |

The other tests:

| File | What it checks |
| --- | --- |
| `tests/mcp_local_images_flow.rs` (14) | The whole call through a scripted peer: the steps in order, the time-outs, the failure and the panic, the cancel during the job, the notifier text, the post time and the call with no connection. After each call it runs the exit path and checks that no task is left open and that the lease went back once. |
| `tests/local_images_disk.rs` (7) | `DiskImages` through the trait that the tool calls, on a real tree. |
| `tests/local_images_races.rs` (13) | A file that changes under the reader, links, pipes and a folder seen by two names. |
| `tests/local_images_places.rs` (3) | The temporary folders. |
| `tests/local_images_hostile.rs` (2) | The cost of the scan on 8 MB of hostile input, under a deadline thread. |
| `tests/local_images_setting.rs` (10) | The setting, the limits and the sentences of the docs and of the tool description that name them. |
| `tests/mcp_real_client.rs` | The official Python client and `rmcp` answer `roots/list` against both servers. |
| unit tests in `local_images/*.rs`, `roots.rs`, `backchannel.rs`, `pyerror.rs`, `requests.rs`, `rpc.rs` | The functions above, one rule each. |

The tests of `local_images_setting.rs` that read documents read `docs/` of the repository, as the Python tests do. A crate packaged without it cannot run them.

Rules that every test follows. A test that looks at time uses a shortened `Timings` value. A hostile input is judged by an absolute limit and not by a ratio, because a ratio cannot see a rescan of the same text. The fuzz set is drawn once in Python with a fixed seed, so a run of the recorder gives the same bytes.
