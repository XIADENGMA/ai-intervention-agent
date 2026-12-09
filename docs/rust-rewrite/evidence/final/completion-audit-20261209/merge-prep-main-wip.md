# Merge prep for the uncommitted `main` work

This note is audit list item 2 only. It does not change the `main` worktree. It does not port the work into Rust.

## Snapshot

| Fact | Value |
| --- | --- |
| `main` tip | `084c664f` |
| Current `main` worktree | 55 modified + 28 untracked = 83 paths |
| Packed snapshot | `docs/rust-rewrite/wip-main/main-wip.tar.gz` (taken 2026-12-02 from the same base) |
| Packed contents | `main-wip.patch` (tracked text changes only) + 8 untracked tests/scripts |

The five new Lottie assets remain in the live `main` tree under `src/ai_intervention_agent/static/lottie/` and `packages/vscode/lottie/`. They are not inside the tarball.

## Theme map of the WIP

| Theme | Tests / scripts | Surfaces that move |
| --- | --- | --- |
| R1124 / R1125 no-task animations and Lottie optimize | `test_no_task_animation_draw_r1124.py`, `test_vscode_no_task_animation_draw_r1124.py`, `test_no_task_animations_assets_r1125.py`, `test_optimize_lottie_r1125.py`, `optimize_lottie.py` | page JS/CSS/template, locales, VS Code webview, Lottie assets |
| R1126 notification permission bar | `test_notification_permission_bar_r1126.py`, `test_notification_permission_change_seen_r1126.py` | notification-manager, template, locales |
| R1127 notification text without Markdown | `test_notification_text_has_no_markdown_r1127.py` | notification-manager and related docs/tests |

## Recommended sequence

1. Commit the 83-path WIP on `main` as one or more named commits. Keep the generated `.br` / `.gz` / `.min.*` copies in sync with the source assets.
2. Open a new branch from that committed `main` tip for the Rust port of those features.
3. Port only after the commit lands. The rewrite branch should not absorb an uncommitted `main` patch by hand copy.
4. Keep `rust-rewrite` merge after that port, or rebase/merge according to the then-current history. Do not treat the 2026-12-02 tarball as newer than the live `main` worktree if the live tree has moved.

## Freshness check on 2026-12-09

The live `main` text diff, excluding generated `.br` / `.gz` / `.min.js` / `.min.css` copies, matched `main-wip.patch` byte for byte. Both sha256 prefixes were `00b885b4f66d1b8d`. The 27 tracked text paths matched. The untracked tests/scripts and Lottie assets named by the pack README are still present in the live worktree.

## What this note does not claim

- It does not start the port. See `port-checklist-main-wip.md` for the Rust touch points.
- It does not touch `/Users/xiadengma/Downloads/arch/ai-intervention-agent`.
