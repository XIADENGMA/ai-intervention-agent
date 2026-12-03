# Brief W26: local images in a prompt, and the client roots

Slice name: `local-images`. Branch: `rust-rewrite-local-images`. Read `docs/rust-rewrite/worker-guide.md` first.

## Goal

The MCP tool lets an agent write `![chart](/work/proj/out/chart.png)` in its prompt. The MCP process reads the file when its folder is allowed, ships the bytes with the task, and rewrites the reference to `/api/tasks/<task_id>/images/<n>`. The Rust MCP server has a hook for this, `LocalImages`, and a stand-in, `PassThrough`, that leaves every prompt as written. Your slice is the real implementation, and the `roots/list` request that gives it the workspace folders of the client.

## Python to port (read every line)

- `local_images.py`, all of it except what is already ported (see below): `Reason`, `SkippedImage`, `PreparedPrompt`, `_Ref`, `_Skip`, `image_url`, `has_image_candidates`, `file_uri_to_path`, `_realpath`, `_is_inside`, `_temp_dirs`, `resolve_allowed_dirs`, the code-range scanner (`_code_ranges`, `_inline_code_spans`, `_in_code`), the Markdown image matcher (`_skip_whitespace`, `_unescape_markdown`, `_match_markdown_image`, `_is_escaped`, `_find_refs`), the path candidates (`_spellings`, `_local_spellings`, `_candidate_paths`, `_locate`), `_read_image`, `_placeholder`, `_html_attribute`, `_markdown_image`, `prepare_prompt_images`, `encode_prompt_images`.
- `server_feedback.py`: `_client_roots` (330-364), `_read_local_images` (366-370), `_prepare_local_images` (373-411), and the three timeouts above them. The tool code that calls them is in `interactive_feedback`; find each call.
- `dir_settings.py` (already in `config::dirs` and `config::prompt_switching`; reuse it, do not copy it).
- The tests under `tests/` that name `local_images`, `_client_roots` or `roots/list`. They list the edge cases. Count them in your report.

Already ported, so import them: `sniff_image_mime`, `parse_prompt_images`, `MAX_IMAGES`, `MAX_IMAGE_BYTES`, `MAX_TOTAL_BYTES` and `PromptLimits` live in `web/uploads/prompt_images.rs`. `aiia_types::PromptImage` is the image type. `normalize_image_dirs` and `DEFAULT_IMAGE_DIRS` are in `config::dirs`. If an import points from `mcp/` into `web/`, move the item to a neutral module (for example `crate::images`) and leave a re-export, so that the two sides do not depend on each other. Log the move.

## Rust modules you own

- `crates/ai-intervention-agent/src/mcp/local_images/` (turn `local_images.rs` into a directory; keep the trait `LocalImages`, `PreparedPrompt` and `PassThrough` with their current paths): for example `scan.rs` (code ranges, references), `paths.rs` (URIs, spellings, allowed folders), `read.rs` (the file reads), `encode.rs`, and `real.rs` with the implementation of the trait, `DiskImages`.
- `crates/ai-intervention-agent/src/mcp/roots.rs`: the `roots/list` request, and the change in `mcp/rpc.rs` that lets the server send a request to the client and wait for the answer. `RpcPeer::client_roots` (`rpc.rs:351`) returns an empty list now.
- `main.rs` or `mcp/server.rs`: where the stdio server is built, use `DiskImages` in place of `PassThrough`. Keep `PassThrough` for tests.
- Vectors and scenarios (below).

## Details that need care

- The trait is synchronous and may block. The tool calls it under a 20 s limit. The client roots come from an async call with a 3 s limit (`CLIENT_ROOTS_TIMEOUT` in `feedback.rs`). Look at `feedback.rs` around line 870 to see how the tool uses both. Keep that code as it is unless a test shows that it differs from Python.
- `roots/list` is a request from the server to the client over the same stdio stream. `rpc.rs` reads one JSON-RPC message per line. It must now tell a response (no `method`, an `id` of a request that the server sent) from a request, match it to the waiting call, and ignore a response nobody waits for. Use ids that cannot collide with the ids of the client. Ask only when the client declared the `roots` capability in `initialize`. A client that does not, a timeout, an error answer and a stream that ends all give an empty list, as in Python. The 2026-07-28 sessionless protocol mentioned in the Python docstring has no server-to-client requests; if the Rust server does not speak it, say so in the API map.
- `file_uri_to_path` has platform rules: `file:///C:/x` on Windows, `file://host/share` UNC, percent-decoding, `file://localhost/`. Write the rules as a table in the API map. The tests of Python run on the host platform only. Port the code with `cfg!(windows)` where Python uses `os.name` or `sys.platform`, and test the Windows branch with a function that takes the platform as an argument, so that the table is tested on every host.
- Resolve paths the way Python does: `realpath` of the existing part, then the rules for `..` and symlinks. Rust's `std::fs::canonicalize` fails on a path that does not exist, and Python's `os.path.realpath` does not. Write the helper that gives the same result, and test it with symlinks, with `..` that leave an allowed folder, with a missing last part and with a filesystem root.
- Open a file without following a final symlink (`O_NOFOLLOW` on Unix; on Windows check the file type after the open) and check that it is a regular file. `unsafe_code` is denied in this workspace. Use `std::os::unix::fs::OpenOptionsExt::custom_flags` with the `libc` constant if `libc` is already a dependency; if it is not, ask whether a dependency is worth it by writing the question in `decisions.tsv`, and use `symlink_metadata` before and after the open.
- The reference scanner is the hard part. Python scans UTF-8 text by code point. Offsets in Rust are bytes. Convert at the edges and test with non-ASCII text before, inside and after a reference, with emoji, and with CRLF.
- Python regexes: `_IMG_TAG_RE`, `_SRC_ATTR_RE` and the others use `re.IGNORECASE` and bounded repeats such as `{0,4096}`. The `regex` crate has no look-behind: `(?<![\w:.\-])` needs a hand-written check. Do not reach for `fancy-regex` without a log line in `decisions.tsv`. `\w` in Python is Unicode; the `regex` crate's `\w` is too, but check the two tables on the characters that differ (record a vector for a list of such characters).
- Placeholders and alt text: copy every escape rule. `_PLACEHOLDER_UNSAFE_RE`, `_ALT_CONTROL_RE`, `_ALT_ESCAPE_RE`.
- `encode_prompt_images` gives a list of dicts. Compare the bytes of the JSON that goes to the Web UI, including key order and base64 padding.

## Tests you must write

1. **Vectors** from the Python module, recorded by a script in `tools/golden/vectors/` (see `mcp_urls.py` and the `uploads_*.py` recorders for the style): `has_image_candidates`, `file_uri_to_path` (as a platform table), `resolve_allowed_dirs` (with a temporary tree: symlinks, relative entries, `~`, `auto`, `[]`, a filesystem root, duplicates), `prepare_prompt_images` (a temporary tree with files of every extension, a fake SVG, a file whose head says another type, a file over the size limit, the total limit, more than 8 images, a symlink to a file outside, a directory named `x.png`, fenced code, inline code with different backtick counts, escapes, nested brackets, titles, angle-bracket destinations, `<img>` tags with each quoting style, duplicate references, more than 256 references), `encode_prompt_images`. Replay them in Rust tests (`tests/vectors_local_images_*.rs`). Prefer many small cases to a few big ones; a failing case must name itself.
2. **A scan fuzz test with the oracle**: generate a few thousand random prompts from a grammar of the pieces above (seeded, in the recorder), record the Python output, replay in Rust. Keep the file under 5 MB compressed.
3. **MCP scenarios** in `contract/mcp/` (see `mcp_call_local_image_paths.json`, which passes with the stand-in because the setting is empty): a call whose prompt links an image inside the temp dir; a call whose folder comes only from the client roots (the harness client must declare `roots` and answer `roots/list`; extend `crates/aiia-contract/src/mcp/` and `tools/golden/` for that); a client that declares `roots` and never answers (3 s); a client with an error answer; a client without the capability. The golden of each is recorded from the Python server, with the oracle Web UI as the peer. Compare the task that the Web UI got (`prompt` and `prompt_images`), not only the tool result.
4. **An exit-path check**: the tool still ends the task and releases the lease when the image work fails or times out.

## Out of scope

The Web UI routes that serve `/api/tasks/<id>/images/<n>` (done in `tasks-read`). The notifier hook (`NewTaskNotifier`) and the Web UI provider (`WebUiProvider`): other slices. Do not edit `web/` except for a move into a neutral module.

## Report

List the Python tests you found and which Rust test covers each. Name every difference between Python and Rust that you could not remove, with the reason. Write `docs/rust-rewrite/api/local-images.md` in the form of the other maps.
