# Worker guide

You port one slice of the Python backend of AI Intervention Agent to Rust. Other workers port other slices at the same time, each in its own git worktree. Read this guide first. Your brief names your slice.

## The project in one paragraph

AI Intervention Agent is an MCP server with a Web UI. An AI agent calls the `interactive_feedback` tool. A page in the browser shows the question. The user answers. The tool returns the answer. The Python code under `src/ai_intervention_agent/` is the baseline. The goal is the same product in pure Rust, with the same behavior. The Python code is both your specification and the oracle you test against. Never edit it.

## Rules

1. **Same behavior.** When the Python code looks wrong, copy it anyway. List each such quirk in your report under "Quirks". Do not fix quirks on your own.
2. **Read all of the Python files of your slice, in full, before you write Rust.** The docstrings and comments hold the reasons for odd behavior. Also read the tests under `tests/` that name your modules. They show intended behavior and edge cases.
3. **Prove behavior with recorded data, not with your own expectations.** Record vectors or goldens from the Python oracle (see below). A test that you wrote from your own reading of the code proves little.
4. **Rust style.** Edition 2024. No `unsafe`. No `unwrap()` or `expect()` outside tests, except to state an invariant that cannot fail, with a message that says why. User input never panics. Libraries return typed errors (`thiserror`). The binary and tests may use `anyhow`.
5. **Clippy and fmt are clean.** `cargo clippy --workspace --all-targets` prints no warning. `cargo fmt --all` changes nothing.
6. **Comments say why, never what.** Doc comments (`//!`, `///`) are short and declarative. No section banners, no commented-out code, no TODO comments.
7. **Prose style for docs, comments and your report.** Short declarative sentences. No em dashes. A colon only before a list or an example. Sentence-case headings. No filler, no praise, no hedging.
8. **Tests check behavior.** Table-driven tests over recorded vectors. Do not test private helpers by name. A test must fail when the behavior breaks and keep passing when only internals change.
9. **Stay in your slice.** Put code under the module directory your brief names. You may add `pub mod` lines, dependencies, and workspace entries that your slice needs. Do not edit other slices' modules, `contract/golden` files that you did not record, or the Python baseline. If you need a change elsewhere, say so in your report.
10. **Never run `git push`, never switch branches, never touch other worktrees.** Commit on your own branch, in small verified units. Commit messages use the conventional form `type(scope): subject`, with a body that says why.
11. **Never delete files with `rm` in the repository.** Use `git rm` for tracked files. Move untracked files to `~/.Trash`.
12. **Do not bump versions.** A release does it with `scripts/bump_version.py`. The goldens hold `<version>`, so a bump changes none of them.

## Environment

Run this in every new shell before you call cargo:

```sh
export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"; hash -r
export CARGO_TARGET_DIR=/private/tmp/aiia-target-<your-slice>
```

`cargo` on the default PATH is a Homebrew toolchain that lacks the wasm target. The rustup toolchain above is the right one. Use your own `CARGO_TARGET_DIR` so that workers do not overwrite each other's binaries.

The oracle Python is `/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python`. Set `AIIA_ORACLE_PYTHON` to it. Run Python tools from your worktree root with `PYTHONPATH=src`, so that the baseline source in your own worktree is the one that runs:

```sh
export AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python
PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py
```

Crates come from a mirror. Network access works for `cargo`. Dependency versions live in the root `Cargo.toml` under `[workspace.dependencies]`. Add a new one there, then reference it with `.workspace = true`. Look up the newest version on the mirror first: `curl -fsS https://mirrors.ustc.edu.cn/crates.io-index/<first two letters>/<next two letters>/<crate> | jq -r 'select(.yanked==false) | .vers' | tail -3`. The lead merges your `Cargo.toml` and `Cargo.lock` edits with the other branches, so keep them small and put each new line in alphabetical order.

## Repository map

| Path | What |
| --- | --- |
| `src/ai_intervention_agent/` | The Python baseline. Read only. |
| `config.toml.default` | The default config template. Embed it with `include_str!`. |
| `crates/aiia-types/` | Wire types shared with the browser page (compiled to WASM too). No I/O. |
| `crates/ai-intervention-agent/` | The server binary and library. Your code goes here. |
| `crates/ai-intervention-agent/src/pycompat.rs` | Python's white space, `float()` and `repr(float)` rules. Done. |
| `crates/ai-intervention-agent/src/notify/bark_options.rs` | `bark_options.py`, fully ported and verified with 28,000 vectors. Done. Config code calls its `normalize_*` functions. |
| `crates/aiia-contract/` | The golden-contract harness. |
| `contract/scenarios/` | HTTP scenario scripts. |
| `contract/golden/` | What the Python oracle answered. Normalized. |
| `contract/vectors/` | Recorded inputs and outputs of Python functions. |
| `contract/pending.txt` | Scenarios the Rust server may still fail. |
| `tools/golden/` | Python tools that run the oracle. |
| `docs/rust-rewrite/` | Plan, decision log, this guide. |

The module layout of the server crate is in `crates/ai-intervention-agent/src/lib.rs`. Each directory has a doc comment that says what belongs there. `web/` is working: `web/headers.rs` (security, CORS and rate-limit headers), `web/limiter.rs` (policy per route), `web/routes/` (one module per route group), `web/state.rs` (`AppState`), `web/events.rs` (SSE bus). `config/model.rs` holds the typed config sections. `config::ConfigHandle` is how code reads the live config.

## Where Python and Rust differ

These differences have already caused real mismatches. Check each one when you port a function.

| Python | In Rust |
| --- | --- |
| `str.split()`, `strip()`, `isspace()` treat U+001C to U+001F, U+0085 and others as white space. | Use `crate::pycompat::{split_whitespace, strip, rstrip, is_space}`. The standard library set is smaller. |
| `float(text)` accepts `1_000`, non-ASCII digits, `inf`, `nan`, and fails on control characters inside the text. | Use `pycompat::float_from_str`. Then `int(float(x))` is `trunc`, and `inf` and `nan` are errors. |
| `str(float)` is `repr`: `1e-05`, `1e+16`, `10000000000.0`. | Use `pycompat::float_repr`. |
| `round()` rounds half to even. `//` and `%` follow the sign of the divisor. | `f64::round_ties_even`, `div_euclid`, `rem_euclid`. |
| `len(s)` and `s[:n]` count code points. | Count `chars()`, never bytes. |
| `re` flags: `IGNORECASE` makes `ſ` equal `s`. `$` also matches before a final newline. `\s` and `\w` are Unicode. | Port each regex by hand. Use `\z` for a strict end. Add vectors with newlines and Unicode letters. |
| JSON from `json.loads` can hold lone surrogates, `NaN`, `Infinity`, and integers of any size. | `serde_json` rejects all three. Python replaces a lone surrogate with U+FFFD at the edge (`text_safety.py`). A request body parser in `web/` will do the same before parsing. Bodies with `NaN`, `Infinity` or integers over 64 bits are rejected as invalid JSON. This is a decided divergence, row `D1` in `decisions.tsv`. |
| `dict` keeps insertion order. | `serde_json::Map` keeps it too (the `preserve_order` feature is on). Do not use `HashMap` where key order shows in a response. |
| `json.loads` parses floats exactly. | The `float_roundtrip` feature of `serde_json` is on for the same result. Do not turn it off. |
| A value that arrives as JSON, TOML or form text and goes through `int()`, `float()`, `bool()`, `str()`. | Take `serde_json::Value`, as in `notify/bark_options.rs`. A typed field cannot hold the bad value that Python quietly turns into a default. |

## Proving behavior

### Vectors: for logic without HTTP

A vector file records what a Python function returned for a list of inputs. Write a recorder at `tools/golden/vectors/<name>.py`. It imports the baseline, calls it, and writes `contract/vectors/<name>.json` (or `.json.gz` when the JSON passes 256 KB; the loader reads both). Write a Rust test in `crates/ai-intervention-agent/tests/vectors_<name>.rs` that loads the file with `aiia_contract::vectors::load` and replays it through `aiia_contract::vectors::Replay`, which prints many mismatches in one run. Commit the recorder and its output.

The finished pair to copy is `tools/golden/vectors/bark_options.py` with `tests/vectors_bark_options.rs`, and `tools/golden/vectors/pycompat.py` with `tests/vectors_pycompat.rs`. Helpers for recorders are in `tools/golden/vectors/_util.py`: `isolate_config`, `tricky_strings`, `numeric_strings`, `case_mix`, `padded`, `ranges`, `write_vectors`.

Rules for a good vector set:

- The recorder is deterministic. Freeze or inject time. Seed all randomness. Use temp directories. Never read the user's real config. Run it twice and check that the output is byte for byte the same.
- Cover every branch of every function, with inputs of every type that can reach it: `None`, booleans, integers, floats, numeric strings, white-space strings, lists, dicts. Keep inputs inside JSON. Write non-finite numbers and huge integers as strings.
- Add random inputs on top of the hand-written ones. Draw them from `TRICKY_CHARS` (every kind of white space, control characters, combining marks, emoji, right-to-left text, the case twins `ſ` and `K`). For each regex, number format or text rule in the function, add a structured generator that builds inputs around that rule and its edges. The first version of `bark_options` passed with 11,000 cases and still missed `https` written with a long `ſ`, until a structured generator for URL schemes was added.
- After the replay passes, break one rule in the Rust code on purpose and check that the test fails. Put the rule back. A vector set that cannot fail proves nothing.
- A case that Python decides by luck (a hash order, a clock, a path) is not a vector. Remove it or pin it.

### Scenarios: for HTTP behavior

A scenario is a script of HTTP requests. The harness runs it against the Python oracle and stores the normalized answers as a golden file. It runs the same script against the Rust server and diffs.

```sh
cargo xtask contract record <name-filter>    # run on the Python oracle, write contract/golden
cargo xtask contract verify <name-filter>    # run on the Rust binary, compare
cargo xtask contract coverage                # which of the 60 oracle routes have a scenario
```

Scenario files live in `contract/scenarios/<name>.json`. The name equals the file stem. See `contract/scenarios/health.json` for the smallest one. Read `crates/aiia-contract/src/scenario.rs` for the full format: `config` overlays `config.toml.default`, `server_args`, `env`, steps `request`, `sse_open`, `sse_collect`, `sleep`, `capture` of ids from responses into `{{vars}}`, and `fuzzy` numbers.

Rules for scenarios:

- Every scenario starts a fresh server with empty state. The first request sees an empty task queue.
- `record` runs the scenario twice on the oracle and refuses it when the two runs differ. Mark moving numbers `fuzzy`.
- Cover each branch of the route: every success shape, every validation error, every status code the Python code can return.
- The rate limiter counts requests per second per client. A scenario that sends more than 10 requests in one second gets 429. Add `sleep` steps, or make that the point of the scenario.
- The harness drops `date`, `server` and `content-length`. Every other header must match exactly, except `etag`, `last-modified` and the rate-limit counters, where presence is enough.
- A scenario that the Rust server may still fail goes into a pending list. The harness reads `contract/pending.txt` and every `*.txt` file in `contract/pending.d/` (for MCP scenarios: `contract/mcp/pending.txt` and `contract/mcp/pending.d/`). A slice writes its own file, `contract/pending.d/<slice>.txt`, with a comment line above each name that gives the reason, and does not edit `pending.txt`. Branches then merge without a conflict. A pending scenario that passes must leave its list, and the verify run prints `UNLIST` until it does.
- The harness claims each server port with a file in `/private/tmp/aiia-contract-ports/`, so two harnesses on one machine never hand out the same port. Do not delete that folder while a run is going.

### Time

Anything that depends on the clock takes a clock as an argument or through a trait, so a test can control it. Do not call `Instant::now()` or `SystemTime::now()` deep inside logic that a test needs to drive.

## Done means

Your slice is done when all of this is true on your branch:

- Every Python function, class and constant in your files has a Rust counterpart or a logged reason for dropping it. The API map says which.
- Each behavior has a recorded test: a vector replay or a golden scenario. A test that you wrote from your own reading of the code does not count alone.
- You broke each main rule on purpose at least once and saw a test fail, then put it back.
- `cargo fmt --all --check` is clean. `cargo clippy --workspace --all-targets` prints no warning. `cargo test --workspace` passes.
- No `todo!()`, `unimplemented!()`, `dbg!`, debugging `println!`, or `#[allow(dead_code)]` that hides unported code.
- Nothing in the repository outside your slice changed, except `Cargo.toml` entries and `pub mod` lines.
- You committed with the pre-commit hooks on. Never use `--no-verify`. The Python hooks run `ruff` on your recorders. Fix what they report.

## Style of the Python port

Port the behavior, not the shape. Python classes with mixins, global singletons, threads and locks have Rust forms that are simpler: a struct with `Arc`, `tokio::sync` primitives, tasks and channels. Use them. Keep the names of public things close to the Python names so that the API map is easy to read. Do not carry over Python test hooks (`reset_for_testing`, `_create_test_instance`) when a constructor that takes its dependencies does the same job.

## What to hand back

1. Code on your branch, committed in small units, each verified.
2. An API map at `docs/rust-rewrite/api/<slice>.md`: a table with every public function, class and constant of your Python files and its Rust counterpart, or "dropped" with the reason. Other workers port the callers of your code from this table.
3. Log each non-obvious choice with `AIIA_SLICE=<your-slice> tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`. The row goes to `docs/rust-rewrite/decisions/<your-slice>.tsv`, so that parallel branches do not edit the same lines. Do not edit `decisions.tsv`.
4. A final message, at most 60 lines, with these headings: Goal, What changed, Verification (the commands you ran and their results), Quirks (Python behavior you copied that looks wrong), Open questions, Branch and last commit.

Do not stop at a partial port. If you find that your slice is bigger than the brief says, finish the core first and list the rest under Open questions.
