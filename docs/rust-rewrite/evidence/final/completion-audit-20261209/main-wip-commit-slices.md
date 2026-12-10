# Proposed commit slices for main WIP (NOT applied)

Hard stop: do not run these commits until an explicit non-away authorize.

Total dirty paths: 83

## docs-changelog (8)
- ` M CHANGELOG.md`
- ` M docs/performance.md`
- ` M docs/performance.zh-CN.md`
- ` M docs/release-checklist.md`
- ` M docs/troubleshooting.md`
- ` M docs/troubleshooting.zh-CN.md`
- ` M docs/workflow.md`
- ` M docs/workflow.zh-CN.md`

## locales (12)
- ` M src/ai_intervention_agent/static/locales/_pseudo/pseudo.json`
- ` M src/ai_intervention_agent/static/locales/_pseudo/pseudo.json.br`
- ` M src/ai_intervention_agent/static/locales/_pseudo/pseudo.json.gz`
- ` M src/ai_intervention_agent/static/locales/en.json`
- ` M src/ai_intervention_agent/static/locales/en.json.br`
- ` M src/ai_intervention_agent/static/locales/en.json.gz`
- ` M src/ai_intervention_agent/static/locales/zh-CN.json`
- ` M src/ai_intervention_agent/static/locales/zh-CN.json.br`
- ` M src/ai_intervention_agent/static/locales/zh-CN.json.gz`
- ` M src/ai_intervention_agent/static/locales/zh-TW.json`
- ` M src/ai_intervention_agent/static/locales/zh-TW.json.br`
- ` M src/ai_intervention_agent/static/locales/zh-TW.json.gz`

## notify-js (6)
- ` M src/ai_intervention_agent/static/js/notification-manager.js`
- ` M src/ai_intervention_agent/static/js/notification-manager.js.br`
- ` M src/ai_intervention_agent/static/js/notification-manager.js.gz`
- ` M src/ai_intervention_agent/static/js/notification-manager.min.js`
- ` M src/ai_intervention_agent/static/js/notification-manager.min.js.br`
- ` M src/ai_intervention_agent/static/js/notification-manager.min.js.gz`

## other (1)
- ` M src/ai_intervention_agent/templates/web_ui.html`

## page-css (6)
- ` M src/ai_intervention_agent/static/css/main.css`
- ` M src/ai_intervention_agent/static/css/main.css.br`
- ` M src/ai_intervention_agent/static/css/main.css.gz`
- ` M src/ai_intervention_agent/static/css/main.min.css`
- ` M src/ai_intervention_agent/static/css/main.min.css.br`
- ` M src/ai_intervention_agent/static/css/main.min.css.gz`

## page-js (12)
- ` M src/ai_intervention_agent/static/js/app.js`
- ` M src/ai_intervention_agent/static/js/app.js.br`
- ` M src/ai_intervention_agent/static/js/app.js.gz`
- ` M src/ai_intervention_agent/static/js/app.min.js`
- ` M src/ai_intervention_agent/static/js/app.min.js.br`
- ` M src/ai_intervention_agent/static/js/app.min.js.gz`
- ` M src/ai_intervention_agent/static/js/settings-manager.js`
- ` M src/ai_intervention_agent/static/js/settings-manager.js.br`
- ` M src/ai_intervention_agent/static/js/settings-manager.js.gz`
- ` M src/ai_intervention_agent/static/js/settings-manager.min.js`
- ` M src/ai_intervention_agent/static/js/settings-manager.min.js.br`
- ` M src/ai_intervention_agent/static/js/settings-manager.min.js.gz`

## r1124-r1125-lottie-assets (20)
- `?? packages/vscode/lottie/checkmark.json`
- `?? packages/vscode/lottie/confetti.json`
- `?? packages/vscode/lottie/fireworks.json`
- `?? packages/vscode/lottie/shapes.json`
- `?? packages/vscode/lottie/windows.json`
- `?? src/ai_intervention_agent/static/lottie/checkmark.json`
- `?? src/ai_intervention_agent/static/lottie/checkmark.json.br`
- `?? src/ai_intervention_agent/static/lottie/checkmark.json.gz`
- `?? src/ai_intervention_agent/static/lottie/confetti.json`
- `?? src/ai_intervention_agent/static/lottie/confetti.json.br`
- `?? src/ai_intervention_agent/static/lottie/confetti.json.gz`
- `?? src/ai_intervention_agent/static/lottie/fireworks.json`
- `?? src/ai_intervention_agent/static/lottie/fireworks.json.br`
- `?? src/ai_intervention_agent/static/lottie/fireworks.json.gz`
- `?? src/ai_intervention_agent/static/lottie/shapes.json`
- `?? src/ai_intervention_agent/static/lottie/shapes.json.br`
- `?? src/ai_intervention_agent/static/lottie/shapes.json.gz`
- `?? src/ai_intervention_agent/static/lottie/windows.json`
- `?? src/ai_intervention_agent/static/lottie/windows.json.br`
- `?? src/ai_intervention_agent/static/lottie/windows.json.gz`

## r1124-r1125-tests-scripts (5)
- `?? scripts/optimize_lottie.py`
- `?? tests/test_no_task_animation_draw_r1124.py`
- `?? tests/test_no_task_animations_assets_r1125.py`
- `?? tests/test_optimize_lottie_r1125.py`
- `?? tests/test_vscode_no_task_animation_draw_r1124.py`

## r1126-permission-bar (2)
- `?? tests/test_notification_permission_bar_r1126.py`
- `?? tests/test_notification_permission_change_seen_r1126.py`

## r1127-or-notify-tests (2)
- ` M tests/test_notification_electron_webview_fallback_r714.py`
- `?? tests/test_notification_text_has_no_markdown_r1127.py`

## tests (3)
- ` M tests/test_build_artifact_freshness_matrix_invariant_r246.py`
- ` M tests/test_lottie_canvas_lifecycle_r727.py`
- ` M tests/test_vscode_heavy_asset_budget_r452.py`

## tooling (4)
- ` M .gitattributes`
- ` M .pre-commit-config.yaml`
- ` M scripts/README.md`
- ` M scripts/ci_gate.py`

## vscode (2)
- ` M packages/vscode/webview-ui.js`
- ` M packages/vscode/webview.ts`

## Suggested commit order / messages

1. `feat(ui): add empty-state Lottie assets and optimize_lottie` (r1124-r1125-lottie-assets + optimize script)
2. `feat(ui): rotate empty-state animations without repeating` (page/webview JS + r1124 tests)
3. `feat(notify): show permission bar when desktop notify blocked` (r1126)
4. `fix(notify): strip Markdown from notification text` (r1127)
5. `docs/chore: sync changelog, budgets, and tooling for R1124-R1127`
