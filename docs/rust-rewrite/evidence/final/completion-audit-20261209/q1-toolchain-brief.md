# Q1 toolchain brief (keep `1.100.1`)

This is not the audit list item 1 (sign-off). That item is closed. This brief is the separate open question named in the round-31 Attention section: whether the pinned toolchain stays at `1.100.1` or is restored to `1.94.0`.

## Current pin

`rust-toolchain.toml` sets `channel = "1.100.1"`. The file says a newer release adds lints, so moving the pin is a change of its own. `Cargo.toml` still keeps the oldest accepted Rust separately.

## Why the maintainer recommendation is to keep `1.100.1`

1. The accepted product verification chain at `d9ab5bc3`, the later Mac gates, and the native arm64 Linux checks all used the current pin.
2. Restoring `1.94.0` would change the compiler and lints. That needs a fresh full verification, not a docs edit.
3. Older page-size notes that mention `1.94.0` are historical measurements, not a reason to roll the pin back after the later accepted runs.

## Maintainer interim decision

Keep `1.100.1`. Do not edit `rust-toolchain.toml` in this pass. If the owner later asks for `1.94.0`, treat that as a product change and re-run the full verification before claiming the branch still holds.

## What is not done here

This brief does not change `rust-toolchain.toml`. Changing the pin would invalidate the current product proof until the full gates are re-run.
