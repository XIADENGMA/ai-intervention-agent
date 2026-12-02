# Brief F7: page slice S3, tabs and composer parking

Slice name: `ui-s3-tabs`. Branch: `rust-rewrite-ui-s3-tabs`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S3 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`multi_task.js:153-263`, `:388-528`, `:615-807`, `:2316-2860`, `:3843-4178`. `feedback_drafts.js` (all).

## Features

F-005 tabs, F-006 copy id and link, F-007 switch, F-009 unsent bar, F-010 per-task composer state, F-014 drafts, the new-task hint of F-008, deep links, realtime autosave.

## Rust modules you own

`aiia-ui::{tabs, composer_port, unsent_bar, deep_link}`, using `aiia-ui-core::{drafts, task_diff}`.

## Parity sections to pass

B (tasks and tabs) and the draft rows of D. Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

You own the seams `ComposerPort`, `Tabs`, `NewTaskHint`. Test with two or more tasks, with drafts saved and restored after a reload, with a task that disappears while it has a draft, and with deep links (`?task=`, hash forms: read the code for the exact forms).

## Out of scope

Everything that another slice owns. Use its seam and its test double.
