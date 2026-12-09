# Rust port checklist for the `main` WIP (R1124–R1127)

Do not start this port until the 83-path WIP is committed on `main`. This checklist only names what the Rust tree will need.

## Snapshot freshness

On 2026-12-09 the live `main` text diff (excluding `.br`, `.gz`, `.min.js`, `.min.css`) matched `docs/rust-rewrite/wip-main/main-wip.tar.gz` / `main-wip.patch` byte for byte. Both sha256 prefixes were `00b885b4f66d1b8d`, and both listed the same 27 tracked text paths. The untracked tests/scripts and Lottie assets are still present in the live `main` worktree.

## Current Rust baseline

- The no-task page already plays `sprout.json` through `crates/aiia-ui/src/animations.rs` and `aiia-ui-lottie`.
- Notification permission status rows already exist in settings.
- The WIP adds five more no-task loops, a permission bar under the header, and notification body text without Markdown. Those pieces are not yet the accepted product of `rust-rewrite`.

## Port slices

| Slice | What lands on `main` | Likely Rust touch points |
| --- | --- | --- |
| R1124 / R1125 no-task loops | five optimized Lottie files in `static/lottie` and `packages/vscode/lottie`; random draw without immediate repeat; `optimize_lottie.py` and freshness hooks | `aiia-ui` animations, `aiia-ui-lottie`, static assets, VS Code panel config attributes (`data-no-content-lottie-json-urls`), docs/hooks that name the files |
| R1126 permission bar | bar under the header while permission is not granted; refresh on Permissions API change, focus, and visibility | `aiia-ui` notifications / template / CSS / locales |
| R1127 plain notification text | notification body has no Markdown | notification send path in `aiia-ui` / notifier seams and any i18n strings that currently rely on markup |

## Suggested verification after the port

1. Asset identity: both copies of each of the five new loops match, and `optimize_lottie.py --check` is green if the script is kept.
2. No-task draw: Web UI and VS Code panel each avoid immediate repeats; failed load falls back to `sprout.json`, then the SVG.
3. Permission bar: appears when permission is not granted; updates when permission changes; dismiss/action behave as on `main`.
4. Notification text: bodies shown to the OS / web Notification API contain no Markdown markers from the task prompt path covered by R1127.
5. Full gates: at least page build, size-gate, focused UI tests, and the three-engine smoke that covers no-task and notification flows.

## Out of scope here

- Committing the `main` WIP.
- Editing `/Users/xiadengma/Downloads/arch/ai-intervention-agent`.
- Changing product code on `rust-rewrite` before that commit exists.
