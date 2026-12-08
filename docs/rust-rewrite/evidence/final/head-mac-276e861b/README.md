# Mac checks at `276e861b`

These are the Mac runs of the Rust code at the current head of `rust-rewrite`. Since `d9ab5bc3`, every commit changes only `docs/`: `git diff --name-only d9ab5bc3 HEAD` lists no path outside `docs/`. So these runs check the same product code as the round-31 chain and the container runs of `cross-platform31`.

| Command | Exit | Result |
| --- | --- | --- |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | no warning and no error |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 4,462 passed, 0 failed, 0 ignored; no `warning:` or `error:` diagnostic |

The words "warning" and "error" do appear in some test and file names in that log (for example `the_gap_warning_is_not_timed ... ok` and `Running tests/web_agent_errors.rs`): 167 test lines and 6 file lines. Every one of those tests passed, and the log has no `FAILED` line and no panic.

The toolchain is the one pinned in `rust-toolchain.toml`, rustc 1.100.1 (`20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`), on aarch64 macOS. The committed page files under `assets/wasm/` were used, as in the round-31 chain. The full test log is not kept here, because it is 415 KB; the totals above are the sums of the `test result` lines of the run.

## Rustdoc at `54ac5b08`

The same product code as above, checked with the rustdoc warnings denied. Both runs exit 0 and have no `warning:` or `error:` line. The logs are `rustdoc-public.txt` and `rustdoc-private.txt`.

| Command | Exit | Result |
| --- | --- | --- |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | 0 | no warning and no error |
| `RUSTDOCFLAGS="-D warnings --document-private-items" cargo doc --workspace --no-deps --locked` | 0 | no warning and no error |

The round-20 log (`evidence/final/product-review20/rustdoc-public-after.txt`) still has 2 warnings from the probe crate under `tools/`. The audit says round 22 cleared them, and this run shows no warning at the current head.
