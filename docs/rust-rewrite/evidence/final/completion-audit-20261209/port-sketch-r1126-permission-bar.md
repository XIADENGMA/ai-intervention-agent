# Port sketch: R1126 notification permission bar

Docs-only. Do not apply to the product tree until an authorized merge of main WIP.

## Goal

Show an in-page hint when desktop notification permission is not granted, so new questions are not silently limited to the page without explanation.

## Artifacts already extracted

- Contract / behavior oracle: `r1126-permission-bar-contract.json` (if present) and related R1126 evidence
- Locale strings: `r1126-locale-hunks.json` (`notify.permissionBar.*`)
- DOM / CSS tokens: `r1126-dom-css-selectors.json`

## Required DOM

- Container id: `#notif-permission-bar`
- Classes: `.notif-permission-bar`, `__text`, `__action`, `__dismiss`

## Behavior outline

1. On load / permission change, call `syncPermissionState` / `watchPermission`.
2. If permission is `default`, show enable copy + Allow button (`enable` / `enableButton`).
3. If permission is `denied`, show blocked copy + dismiss (`blocked` / `dismiss`).
4. Persist dismiss via `permissionHintDismissed` so the bar does not nag every visit after dismiss.
5. Emit / listen for `notification-permission-changed` so Electron / webview fallbacks stay in sync (see R714 notes elsewhere).

## Rust / WASM landing zones (when authorized)

- UI shell HTML template that hosts the bar
- Notification manager JS (or WASM-bound helper) for permission watch + request
- Locale JSON under static locales (en, zh-CN, zh-TW, _pseudo)
- CSS for the bar layout; keep brand tokens consistent with existing theme

## Hard stops

- Do not merge main WIP or bump Cargo.lock from this sketch alone.
- Do not change product freeze tip without an explicit authorize reply.
