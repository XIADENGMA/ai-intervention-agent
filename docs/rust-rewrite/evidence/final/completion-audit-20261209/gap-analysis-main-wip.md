# Gap analysis: signed-off Rust tree vs packed `main` WIP (R1124–R1127)

Read-only. No product edit. Sources: `docs/rust-rewrite/wip-main/main-wip.tar.gz` (27 tracked text paths in `main-wip.patch` + 8 untracked files) and the current rust-rewrite tree.

## Verdict

The signed-off Rust product still ships one no-task loop (`sprout.json`) and settings permission rows. It does not yet ship the five extra loops, the header permission bar, or the plain-text notification body stripper from the `main` WIP. That is expected: those changes stay blocked until the 83-path WIP is committed on `main`.

## What the pack contains

| Bucket | Count | Notes |
| --- | --- | --- |
| Tracked text in `main-wip.patch` | 27 | Web UI, VS Code panel, locales, CSS, docs, a few older tests, hooks |
| Untracked tests / script | 8 | R1124–R1127 tests + `optimize_lottie.py` |
| Binary / Lottie JSON pairs | outside the patch | Live on the `main` worktree; the guard already proves they match the pack copies |

## Slice gaps

### R1124 / R1125 — six no-task loops

On `main` WIP:

- Pool is `sprout.json` plus five optimized files (`checkmark`, `confetti`, `fireworks`, `shapes`, `windows`).
- Draw skips the previous index; storage key `aiia-no-task-animation`.
- VS Code adds plural `data-no-content-lottie-json-urls` while keeping the singular URL as the first entry / fallback gate.
- `scripts/optimize_lottie.py` owns the five names and a `--check` mode.

On rust-rewrite today:

- `crates/aiia-ui/src/animations.rs` and `aiia-ui-lottie::player::ANIMATION_URL` still point at one file: `/static/lottie/sprout.json`.
- Static tree has `sprout.json` and `hourglass.json` only.
- `packages/vscode/webview.ts` still exposes only `data-no-content-lottie-json-url`.

Port implication: one draw helper shared by Web UI and VS Code semantics; asset copies must stay byte-identical; keep singular URL for back-compat with the VS Code tests that require it when the plural list is absent.

### R1126 — permission bar

On `main` WIP:

- Template id `notif-permission-bar` sits in the main container immediately after the header.
- Locale keys under `notify.permissionBar.*`.
- `notificationManager` refreshes on Permissions API change, focus, and visibility; fires `notification-permission-changed` when the cached permission differs.

On rust-rewrite today:

- Settings already show permission status rows (`crates/aiia-ui/src/settings/manager.rs`).
- There is no header bar element or equivalent CSS / i18n surface yet.

Port implication: new bar UI plus a live permission refresh path. Do not confuse it with the settings status rows.

### R1127 — plain notification text

On `main` WIP:

- `test_notification_text_has_no_markdown_r1127.py` locks a stripper that removes Markdown markers before the OS / web Notification body is shown, including hostile / truncated cases.

On rust-rewrite today:

- Bark still has its own markdown channel options; that is a different path.
- The browser / OS notification body path must be traced at port time against the R1127 table; do not assume Bark changes are in scope.

## Gate recheck during this audit

Host path note: `~/.cargo/bin/rustup` is a broken symlink to missing `/opt/homebrew/bin/rustup-init`. Use the toolchain bin directly:

`/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/bin`

With that PATH, `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` both exited 0 with no `warning:` or `error:` lines. Log: `gate-recheck/fmt-clippy.txt`.

## Still not started here

- Commit on `main`.
- Copy Lottie files into the Rust tree.
- Any crate / template / locale product edit on `rust-rewrite`.
