# Linux and Windows runs at `d9ab5bc3`, after the round-31 sign-off request

These runs came after the round-31 chain (`evidence/final/product-review31/`), which ran on macOS only. They build and test the product code of `d9ab5bc3`, the commit that the chain verified. Every commit after `d9ab5bc3` changes only `docs/`: `git diff --name-only d9ab5bc3 HEAD` lists no path outside `docs/`. No code was changed for these runs, and no GitHub runner was used.

## Results

| Run | Command | Exit | Result |
| --- | --- | --- | --- |
| Linux tests | `cargo test --workspace --locked --no-fail-fast` | 0 | 4,458 passed, 0 failed, no rustc warning (`linux-test-r2.txt`) |
| Linux clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | no warning, no error (`linux-clippy.txt`) |
| Windows check | `cargo check -p ai-intervention-agent --all-targets --target x86_64-pc-windows-gnu` | 0 | finished, no warning, no error (`windows-check.txt`) |
| Windows clippy | `cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-gnu -- -D warnings` | 0 | no warning, no error (`windows-clippy-r2.txt`) |

All four ran in the `rust:1.100.1-bookworm` container, which is the toolchain pinned in `rust-toolchain.toml`, on aarch64 Linux (Docker on an Apple silicon Mac). The exact commands are in `docker-commands.txt`.

## What the copy contained

The copy was made from the Mac worktree with `rsync`, and its `.git` was replaced by a scratch repository (`docker-commands.txt`). Compared with `git archive d9ab5bc3`, no tracked file differs: `crates/`, `contract/`, `xtask/`, `packaging/`, `tools/`, `Cargo.lock`, `Cargo.toml` and `rust-toolchain.toml` are the same. The copy also has files that git ignores:

- `crates/ai-intervention-agent/assets/wasm/` holds 10 files that git ignores: the page script, the page module, the loader and the manifest, each with a Brotli and a gzip copy. The round-31 chain built them on the Mac at `d9ab5bc3` (`evidence/final/round31/Q05-build.txt`: wasm-bindgen 0.2.130, wasm-opt 134). The containers did not use them. A page built in a container has other bytes, because the host triple that rustc reports is part of the build: a Mac build with only that line changed gives the container's bytes exactly (`evidence/final/page-host31/`, decision row 335). The tool versions were tested and did not change the bytes (row 336). So these runs test the Rust code of `d9ab5bc3`, compiled on Linux, next to the committed Mac-built page files.
- The `aiia-ui` crate also has a `dist` folder, with 4 files from an older trunk build. Git ignores it, and no code reads it.
- The repository root has an `artifacts` folder that git ignores. It holds an old tmp folder, and no Rust code reads it.

## Two first runs that failed

Both failures were in the environment, and both were fixed without touching the product. The failed logs are kept here.

1. Linux tests, run 1 (`linux-test-r1.txt`, exit 101). One test failed: `this_checkout_reports_a_commit` in `crates/ai-intervention-agent/tests/process_meta_checkout.rs`. The test expects a real checkout and returns early only when `../../.git` is missing. The copy's `.git` was a file that pointed at the Mac's repository, which the container cannot read, so `build_info_at` returned `BuildInfo { git_commit: "unknown", git_branch: "unknown", git_dirty: "unknown" }`. The copy got a repository of its own, with the same files committed, and run 2 passed.
2. Windows clippy, run 1 (`windows-clippy-r1.txt`, exit 101). The container had no Windows target, because each container is removed after its run. The next container installs MinGW and the target first (`windows-clippy-r2-setup.txt`), and run 2 passed.

## The difference in the number of tests

The macOS run of round 31 had 4,462 passing tests, and the Linux run has 4,458. The two lists of test names differ in eight places, and each one is behind a platform gate (`platform-gating.txt`):

- Six tests do not run on Linux. Five are in the two macOS-only files, `gap_notify_system_macos_sender.rs` and `gap_notify_system_macos_show.rs`. The sixth is behind `#[cfg(not(target_os = "linux"))]` in `open_b_process_block.rs`, so it runs on macOS and not on Linux.
- Two tests run only on Linux: `linux::the_open_fds_count_the_descriptors_of_the_process` and `linux::the_thread_count_counts_the_threads_of_the_process`, both in `mod linux`, behind `#[cfg(target_os = "linux")]`.

4,462 − 6 + 2 = 4,458, so the count is explained by the gates alone.

## Earlier Linux and Windows runs

These are not the first Linux or Windows checks of the project. The verification table of `docs/rust-rewrite/audit.md` lists earlier Linux container runs, and its Windows paragraph lists two earlier Windows target runs (`evidence/final/windows-run1/` and `windows-run2/`). Every earlier Linux run recorded in `evidence/final/` (the `commit.txt` of `evidence/final/linux/` and of the `linux-run` folders), and both Windows runs, were at commits before `6224099d`. Four commits changed `crates/ai-intervention-agent/src/web/linger.rs` in rounds 30 to 32 (`6224099d`, `edbe1f4c`, `197ed1b9` and `d9ab5bc3`). So these are the first Linux and Windows runs of the current `linger.rs`, and the first runs at `d9ab5bc3`.

## Correction to the sign-off request

The round-31 sign-off request said that no Linux or Windows build had been made. That was wrong for the project as a whole, because the earlier runs listed above exist. It is right only for the round-31 chain, which ran on macOS. This folder records the runs at `d9ab5bc3`. The correction is row 330 of `docs/rust-rewrite/decisions.tsv`. Rows 331 to 333 record the corrections to row 328 and the notes on the copy and on the hooks.

## Changes made by the commit hooks

The repository's `.gitattributes` sets `* text=auto eol=lf`. The two apt setup logs (`windows-check-setup.txt` and `windows-clippy-r2-setup.txt`) had CRLF line endings, 39 in each file, and git stored them with LF. Each log also had 21 bare carriage returns, which apt uses to redraw its progress line, and one space before a carriage return. The pre-commit hook `mixed-line-ending` turned the bare carriage returns into line breaks, and the hook `trailing-whitespace` removed the space. The committed files are therefore the raw captures with every line break written as LF and no space before a line break: 3,689 bytes, against 3,729 in the raw capture. The hook `end-of-file-fixer` also removed one empty line at the end of `linux-test-r2.txt` (430,686 bytes became 430,685), the same fix as for `round31/Q06-test.txt` (decision row 324). Decision rows 333 and 334 record these changes. The raw captures were kept outside the repository.

## What this does not show

- The Windows test binary was not run. The Windows runs compile and lint the code, so the behavior on Windows is not covered.
- No GitHub runner has run this code. The workflows of this repository run only after a push, and no push has been made.
- The Linux runs used aarch64 in a container on an Apple silicon Mac. An x86_64 Linux machine was not used.
- The page files under `assets/wasm/` are the committed Mac-built files. A page built in a container has other bytes (see "What the copy contained" and `evidence/final/page-host31/`). None of the runs in this folder used a container-built page.
