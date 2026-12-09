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

## Concrete files on this tree (read-only map)

Do not edit these until the `main` WIP is committed. This list is only so the port does not start from a blank search.

### R1124 / R1125

- `crates/aiia-ui/src/animations.rs` — page start, fetch, and board hooks. Module docs already say only `sprout.json` is here and that a random pick among more files is unfinished work.
- `crates/aiia-ui-lottie` — `ANIMATION_URL` is the single constant that names the served file today (`/static/lottie/sprout.json`).
- `src/ai_intervention_agent/static/lottie/` — currently `sprout.json` and `hourglass.json` only.
- `packages/vscode/lottie/sprout.json` — VS Code copy today.
- `packages/vscode/webview.ts` — still exposes singular `data-no-content-lottie-json-url` (one URL). The WIP on `main` switches to a plural URL list for the five loops.
- `packages/vscode/webview-ui.js` — no-content Lottie load / retry path for the panel (still singular URL).

### R1126

- `crates/aiia-ui/src/settings/manager.rs` — already renders `notification-permission-status` and related rows in settings. The WIP bar under the header is a separate surface, not this settings row.
- Expect new UI / CSS / locale keys next to the header shell and the notification manager seams (search those crates when the port starts; do not invent paths here).

### R1127

- Trace the task-prompt → OS / web Notification body path in `aiia-ui` notify seams and any server notify providers that still format Markdown for the browser path. Bark markdown options are a different channel and are out of this slice unless the R1127 tests on `main` name them.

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
