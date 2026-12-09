# R1126 notification permission bar — port sketch (docs only)

Do not implement until the `main` WIP is committed.

## Product rule

While desktop notifications are enabled in settings but the browser permission is not `granted`, show a status bar under the header. Offer an allow action when the permission is still `default`. Point to site settings when it is `denied`. Hide on dismiss until the next full load. Refresh when the Permissions API, focus, or visibility reports a change so settings “Notification check” stays honest without a reload.

## Behaviour locked by the R1126 tests

1. Template: `#notif-permission-bar` inside the main `.container`, immediately after `.header`, starts `hidden`, `role="status"`.
2. i18n keys: `notify.permissionBar.enable`, `enableButton`, `blocked`, `dismiss`.
3. `syncPermissionState()` is the single reader of `Notification.permission`; it fires `notification-permission-changed` only when the cached value differs.
4. Settings status rows call the same sync so they do not lag behind the bar.

## Likely Rust landing zones

- Page template / CSS / locales for the bar shell.
- Notification manager seam in `aiia-ui` (permission cache, event, bar show/hide).
- Settings manager already has permission rows; wire them to the same sync, do not duplicate the bar there.

## Verification after the port

1. Structural tests for placement and i18n attributes.
2. Permission flip cases: default → granted / denied / back, with and without Permissions API.
3. Focus and visibility refresh paths.
4. Dismiss hides until reload; allow button requests permission when `default`.
