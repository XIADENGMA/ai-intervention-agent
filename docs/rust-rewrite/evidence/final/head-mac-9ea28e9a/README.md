# Mac checks at `9ea28e9a`

These are the Mac runs of the Rust code at the current head of `rust-rewrite`. They repeat the `276e861b` runs in the folder above, because four docs commits have landed since then. `git diff --name-only 276e861b HEAD` lists no path outside `docs/`, so the product code is the same as in those runs.

| Command | Exit | Result |
| --- | --- | --- |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | no `warning:` or `error:` line |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 4,462 passed, 0 failed, 0 ignored |
| `uv run pytest -q -o log_cli=false -n 4 --dist=loadfile` | 0 | 6,485 passed, 3 skipped, 1,342 subtests passed |
| `uv run pytest` on the three guard test files that read `docs/` | 0 | 408 passed |

The clippy run finished in 0.68 s, because the build was already cached. Cargo replays the warnings of a cached unit, so this run still shows any warning. Its output is in `clippy-output.txt`. The pytest output is in `pytest-output.txt`, and it has no `warning`, `error`, `failed`, or `traceback` line.

The cargo test log has 624 lines that match "warning", "error", "panicked", or "failed". Each one is one of three kinds: 411 `test result: ok` summary lines with `0 failed`; 207 test names that end in `... ok`, such as `the_gap_warning_is_not_timed ... ok`; and 6 `Running` lines that name a test file. None of them is a `FAILED` line, a panic, or a diagnostic. The 6 `Running` lines are in `cargo-test-words.txt`.

At the same time, `tools/check-main-untouched.sh` passed all five checks, and `main` is still at `084c664f`.

The full cargo test log (416 KB) is not kept here. The totals are the sums of the `test result` lines of the run. The toolchain is the one pinned in `rust-toolchain.toml`, rustc 1.100.1 (`20ddd0171 2026-11-25`), on aarch64 macOS. This run covers the Mac only. The page build and the other platforms have their own folders under `evidence/final/`.
