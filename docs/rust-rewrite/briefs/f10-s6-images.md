# Brief F10: page slice S6, images

Slice name: `ui-s6-images`. Branch: `rust-rewrite-ui-s6-images`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S6 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`image-upload.js` (all).

## Features

F-018 pick, paste and drop, F-019 limits and compression, F-020 previews and the large view.

## Rust modules you own

`aiia-ui::images`, using `aiia-ui-core::image_rules`.

## Parity sections to pass

D (composer), the rows for images. Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

Compression runs through a canvas: the output must stay within the same size class as the oracle for the same inputs (JPEG, PNG, WebP, GIF, a huge image, a tiny image, a transparent PNG, a rotated JPEG with EXIF). You own the seam `Images { collect, clear, count }`. Compare the bytes that the page uploads to `/api/tasks/<id>/submit` (capture with Playwright route interception).

## Out of scope

Everything that another slice owns. Use its seam and its test double.
