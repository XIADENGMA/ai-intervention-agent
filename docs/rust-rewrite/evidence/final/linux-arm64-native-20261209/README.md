# Native Linux arm64 checks at `cc90d412`

These are the Linux arm64 checks of the Rust code at the current head of `rust-rewrite`, using the same page assets that the CI replay built from `binaryen` `version_133`.

| Command | Exit | Result |
| --- | --- | --- |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 4,458 passed, 0 failed, 0 ignored |
| `cargo test --test contract rust_server_matches_the_golden_contract -- --exact` | 0 | 1 passed |

The workspace log has no lines that start with `warning`, `error`, `FAILED`, `panicked`, or `traceback`.

The focused contract test passes on native Linux arm64 with the CI-built page assets copied in from the replay.

The x86_64 Docker replay on this Mac is not representative: under amd64 emulation, `Command::spawn` returns `Ok` for missing programs, which shifts the fake-Bark contract scenario and creates false failures. The native arm64 run is the one that counts.
