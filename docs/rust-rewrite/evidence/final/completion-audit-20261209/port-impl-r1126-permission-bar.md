# Implementation plan: R1126 notification permission bar (Rust)

Docs only. Do not change product code until authorized.

## Goal

When desktop notification permission is `default` or `denied`, show `#notif-permission-bar` with enable/blocked copy and dismiss. Keep Electron/webview permission-change sync working.

## Evidence already extracted

- Contract: `r1126-permission-bar-contract.json`
- Locales: `r1126-locale-hunks.json`
- DOM/CSS: `r1126-dom-css-selectors.json`, `port-sketch-r1126-permission-bar.md`

## Behaviour anchors (from main WIP)

- Kind via `NotificationManager.permissionHintKind(snapshot)` → `enable` | `blocked` | `none`
- DOM: `#notif-permission-bar`, `__text`, `__action`, `__dismiss`
- i18n keys: `notify.permissionBar.{enable,enableButton,blocked,dismiss}`
- Dismiss sets `permissionHintDismissed`; changing kind resets dismiss
- Wire once per bar element (`permissionBarWired`)

## Rust landing zones

| Area | Notes |
| --- | --- |
| Page HTML / `aiia-ui-web` els | Add the bar nodes if missing from the Rust page shell |
| `aiia-ui` notifications | Extend existing `Notifications` / permission seams (`vectors_ui_notify.rs` already covers permission prompts) |
| Locales JSON | Add `notify.permissionBar.*` for en / zh-CN / zh-TW / _pseudo |
| CSS | Port `.notif-permission-bar*` rules with brand tokens |

## Suggested tests

- Kind matrix: granted→none, default→enable, denied→blocked
- Dismiss hides until kind changes
- Action button calls existing `request_permission` path
- No Markdown / no warning in test logs

## Authorize gates

1. Main WIP committed or abandoned.
2. Explicit “port R1126 into rust-rewrite”.
3. After: UI notify vectors + browser smoke for permission bar.
