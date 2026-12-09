# Dry-run commit plan for the 83-path `main` WIP

This is a plan only. It was not executed. Do not run it until the owner explicitly authorizes commits on `main`.

Base: `084c664f`. Current count: 55 modified + 28 untracked = 83.

## Suggested split

### Commit A — no-task animations and Lottie optimize (R1124 / R1125)

Message idea: `feat: diversify no-task Lottie loops and keep them optimized`

Include:

- assets: both copies of the five new loops, plus their `.br` / `.gz` where present
- `scripts/optimize_lottie.py`, `.gitattributes`, `.pre-commit-config.yaml`, `scripts/ci_gate.py`, `scripts/README.md`
- page/panel draw code: `static/js/app.js` (+ generated copies), `packages/vscode/webview.ts`, `packages/vscode/webview-ui.js`, `templates/web_ui.html`, CSS as needed for the empty state
- docs: `docs/performance.md`, `docs/performance.zh-CN.md`, related checklist/workflow notes that describe the loops
- tests: `test_no_task_animation_draw_r1124.py`, `test_vscode_no_task_animation_draw_r1124.py`, `test_no_task_animations_assets_r1125.py`, `test_optimize_lottie_r1125.py`, and the touched freshness/budget/lifecycle tests

### Commit B — notification permission bar (R1126)

Message idea: `feat: show a notification permission bar and refresh on permission change`

Include:

- `static/js/notification-manager.js` (+ generated copies), related CSS/template/locale keys for the bar
- tests: `test_notification_permission_bar_r1126.py`, `test_notification_permission_change_seen_r1126.py`
- docs/troubleshooting lines that mention the bar, if they are only about this feature

### Commit C — plain notification text (R1127)

Message idea: `fix: keep notification bodies free of Markdown`

Include:

- remaining notification-manager / locale / docs pieces specific to Markdown stripping
- `tests/test_notification_text_has_no_markdown_r1127.py`
- any leftover `CHANGELOG.md` / troubleshooting lines for this fix

### Shared leftovers

If a file mixes A+B+C (for example `CHANGELOG.md`, locale files, `settings-manager.js`), put it in the earliest commit that needs it, or make a fourth docs/chore commit after the three feature commits. Prefer keeping generated `.min` / `.br` / `.gz` copies with their source file in the same commit.

## Pre-commit commands to run on `main` after authorization

```bash
cd /Users/xiadengma/Downloads/arch/ai-intervention-agent
uv run --frozen python scripts/optimize_lottie.py --check
uv run --frozen pytest -q \
  tests/test_no_task_animation_draw_r1124.py \
  tests/test_vscode_no_task_animation_draw_r1124.py \
  tests/test_no_task_animations_assets_r1125.py \
  tests/test_optimize_lottie_r1125.py \
  tests/test_notification_permission_bar_r1126.py \
  tests/test_notification_permission_change_seen_r1126.py \
  tests/test_notification_text_has_no_markdown_r1127.py
```

Then stage by the groups above and create the commits. Do not use `--no-verify`.

## After those commits

1. Refresh or retire `docs/rust-rewrite/wip-main/main-wip.tar.gz` from the rust-rewrite worktree, because it will be stale.
2. Open a port branch and follow `port-checklist-main-wip.md`.
