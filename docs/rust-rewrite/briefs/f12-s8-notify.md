# Brief F12: page slice S8, notifications and the ios hint

Slice name: `ui-s8-notify`. Branch: `rust-rewrite-ui-s8-notify`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S8 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`notification-manager.js` (all). `app.js:2352-2377`. `ios_a2hs_hint.js` (all).

## Features

F-029 notification, F-030 sound, F-031 vibration, F-032 permission state (logic), F-039 iOS hint, service worker registration.

## Rust modules you own

`aiia-ui-web::{notify, audio}`, `aiia-ui::{notifications, ios_hint}`.

## Parity sections to pass

F (notifications), H (the install and offline rows). Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

Audio unlock works after the first click in Chromium and WebKit. The service worker stays the 255-line JavaScript file: you only register it, the way the old page does. The unfinished work of the owner changes `notification-manager.js` (permission bar, text without Markdown): read the patch in the WIP tarball (`worker-guide-ui.md`) and the eight tests in it, and list what the Rust page must also do, without implementing it unless the brief of the lead says so. You own the seam `Notifier::dispatch`.

## Out of scope

Everything that another slice owns. Use its seam and its test double.
