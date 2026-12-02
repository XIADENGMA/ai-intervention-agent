# API map: ui-lottie

JS source: `src/ai_intervention_agent/static/js/app.js` lines 153-603 (the sprout of the no-task
page), `static/js/lottie.min.js` (lottie-web 5.12, canvas renderer) and `static/lottie/*.json`.
Rust module: `crates/aiia-ui-lottie`. Tools: `cargo xtask lottie-scan` and `tools/lottie-parity`.

## What it replaces

The page loads `lottie.min.js` (305 KB, 63.7 KB brotli) to play one static animation. The crate
reads that file itself, makes the canvas calls that lottie-web makes, and keeps the same frame
clock. The calls are the same, so the pixels are the same: 11,040 frames in Chromium and WebKit
differ from lottie-web by nothing at all.

It has four parts. The first three run on the build machine, so a test can drive them.

| Layer | What it does | Where |
| --- | --- | --- |
| Reader and renderer | `parse` reads a file into an `Animation`. `Renderer` draws a frame on a `Canvas2d`. | `parse.rs`, `render.rs`, `styles.rs`, `matrix.rs`, `canvas.rs` |
| Clock | `Manager` is `animationManager`, `Clock` is the time of one `AnimationItem`, `Item` ties the clock, the renderer and a canvas. | `clock.rs`, `item.rs` |
| Player | The rules of `app.js` as a state machine over a `Host` trait. It reads no clock and no DOM. | `player.rs` |
| Browser glue | `WebCanvas`, `WebHost`, `WebPlayer`. Built for `wasm32` only. | `web.rs` |

## Use

In the page crate, for `wasm32`. The page owns the fetch: `request_data` must not answer before it
returns, so the answer comes from a task.

```rust
use std::cell::OnceCell;
use std::rc::Rc;
use aiia_ui_lottie::player::ANIMATION_URL;
use aiia_ui_lottie::web::{WebError, WebPlayer};

fn start_sprout() -> Result<Rc<OnceCell<WebPlayer>>, WebError> {
    let slot: Rc<OnceCell<WebPlayer>> = Rc::default();
    let weak = Rc::downgrade(&slot);
    let player = WebPlayer::mount(move || {
        let weak = weak.clone();
        wasm_bindgen_futures::spawn_local(async move {
            // `None` for a network error and for a status that is not 2xx.
            let text = fetch_text(ANIMATION_URL).await;
            if let Some(slot) = weak.upgrade()
                && let Some(player) = slot.get()
            {
                player.data_loaded(text.as_deref());
            }
        });
    })?;
    let _ = slot.set(player);
    if let Some(player) = slot.get() {
        player.init();
    }
    Ok(slot)
}
```

`fetch_text` is the page's own fetch. Keep the returned handle for as long as the page lives.
Dropping a `WebPlayer` removes its listeners, its timers, its observer and its frame request, and
takes the canvas out of the container.

On the build machine, to read a file and draw a frame:

```rust
use aiia_ui_lottie::{Item, Manager, Options, Palette, RecordingCanvas, parse};

let animation = parse(&text, Palette::Light)?;
let mut manager = Manager::new();
let options = Options { looping: true, autoplay: false };
let mut item = Item::load(animation, RecordingCanvas::new(), 1.0, (120.0, 120.0), options, &mut manager);
item.go_to_and_stop(&mut manager, 12.0, true);
let calls = item.canvas_mut().take();
```

To test the rules of the page, implement `Host` with a fake (see `tests/vectors_player.rs`) and
call the `Player::on_*` methods. Time comes in as an argument of `Player::on_frame`.

## The rules

These are the rules of `app.js`. A recorded replay of the real page checks each one.

- The animation plays only while the page is shown, the window is in front and the container has a
  size. Otherwise it pauses where it is. It is never destroyed for that.
- The window counts as in front until a `blur` says otherwise. Focus is known from events and never
  from `document.hasFocus()`. A page that is shown again, a restore from the back and forward
  cache (`pageshow` with `persisted`), a click, a key press and a `focus` put it in front again.
- The colours are baked into the parsed animation. A `theme-changed` event rebuilds the animation
  50 ms later, keeps the frame, and does nothing when the palette is the same. A page without a
  `data-theme` attribute is dark.
- One fetch at a time. A failed fetch is not kept, so the next `init` asks again. Text that is not
  JSON counts as a failed fetch.
- An answer that comes after `pagehide` or `retire` is dropped, and a later start takes over the
  wait.
- When the data does not load, does not parse, or the canvas cannot be made, the inline SVG
  (`player::FALLBACK_SVG`) takes the place of the canvas.
- A `retire` stops the sprout for good, until `reactivate`. The page uses it for the closed state.

## Map

| JS (`app.js`) | Rust | Notes |
| --- | --- | --- |
| `HOURGLASS_ANIMATION_URL` | `player::ANIMATION_URL` | |
| the element id `hourglass-lottie` | `player::CONTAINER_ID` | `Host::container` looks it up on every call, as `getElementById` does. |
| `hourglassAnimation` | `Player::item() -> Option<&Item<_>>`, `item_mut` | |
| `_lottieLoadPromise`, `_ensureLottieLoaded` | dropped | There is no `lottie.min.js` to load. The template drops the `<script>` tag and `window.AIIA_LOTTIE_JS_URL`. |
| `_hourglassDataPromise`, `_hourglassDataText`, `_ensureHourglassData` | `Host::request_data`, `Player::data_loaded(Option<&str>)` | The page crate does the `fetch`. The warning in the console is dropped. |
| `_hourglassPalette` | private, in `Player` | |
| `_hourglassObserver`, `_observeHourglassContainer`, `_disconnectHourglassObserver` | `Host::observe_container`, `Host::unobserve_container`, `Player::on_container_resized` | The player ends an old watch before it starts a new one. `WebHost` uses `ResizeObserver` when the browser has it. |
| `_hourglassThemeTimer`, `_clearHourglassLifecycleTimers` | `Timer::ThemeRebuild`, `Host::start_timer`, `Host::clear_timer`, `player::THEME_REBUILD_DELAY_MS` | 50 ms. |
| `_hourglassLifecycleToken` | dropped | The player waits for one answer at a time and `dispose` ends the wait, so the token could never differ. A mutation check proved it unreachable. |
| `_hourglassLifecycleDisposed`, `_hourglassLifecycleRetired` | private, in `Player` | |
| `_hourglassLifecycleHandlersInstalled`, `installHourglassAnimationLifecycleHandlers` | `web::WebPlayer::mount` | Listens to `pagehide`, `pageshow`, `visibilitychange`, `blur`, `focus`, `pointerdown`, `keydown` and `theme-changed`. Each one calls a `Player::on_*` method. The listeners go when the `WebPlayer` is dropped. |
| `AMBIENT_PAUSED_CLASS` | `player::AMBIENT_PAUSED_CLASS` | |
| `AMBIENT_INTERACTION_EVENTS` | `WebPlayer::mount`, `Player::on_interaction` | Capture phase, passive. |
| `_ambientWindowFocused` | private, in `Player` | |
| `_ambientAnimationsPaused` | `Player::ambient_paused` | |
| `_syncAmbientClass` | `Host::set_ambient_paused` | |
| `_syncAmbientAnimations`, `_setAmbientWindowFocused` | `Player::on_blur`, `Player::on_focus` | |
| `_isHourglassLifecycleActive` | private, `Player::is_active` | `isConnected` and `document.body.contains` become "the container is found by id". |
| `destroyHourglassAnimation` | private | Empties the container, as `destroy()` of lottie-web does. |
| `disposeHourglassAnimationLifecycle` | `Player::on_pagehide`, and `Drop` | |
| `retireHourglassAnimation` | `Player::retire`, `WebPlayer::retire` | |
| `_currentHourglassPalette` | `Host::palette` | `WebHost` reads `data-theme` of `<html>`: `light` is `Palette::Light`, anything else is `Palette::Dark`. |
| `_invertLottieRgb`, `_invertLottieColors` | `Palette::Dark` in `parse` | The reader inverts red, green and blue of each fill colour as it reads it. |
| `_hourglassAnimationData` | `parse::parse(&str, Palette) -> Result<Animation, ParseError>` | |
| `_syncHourglassPlayback` | `Player::sync_playback`, `WebPlayer::sync_playback` | |
| `renderSproutFallback` | `Host::show_fallback(FALLBACK_SVG)` | The `catch` that writes `t("status.waiting")` is dropped: `set_inner_html` of fixed markup cannot fail. |
| `_createLottieAnimation` | private, `Player::create` | |
| `initHourglassAnimation` | `Player::init`, `WebPlayer::init` | |
| `updateLottieAnimationColor` | private, `Player::update_color` | Runs when the theme timer fires and when `init` finds a live animation. |
| `window.addEventListener("theme-changed", ...)` | `Player::on_theme_changed` | |

The calls of the page into lottie-web:

| JS | Rust |
| --- | --- |
| `lottie.loadAnimation({ renderer: "canvas", loop: true, autoplay: true, animationData, rendererSettings: { preserveAspectRatio: "xMidYMid meet" } })` | `Item::load(animation, canvas, dpr, size, Options::default(), &mut manager)`. `Host::new_canvas` makes the canvas. |
| `addEventListener("DOMLoaded", ...)` | `Timer::Loaded(n)`. lottie-web sends the event from a zero timeout. |
| `addEventListener("error", ...)` | dropped. A file that lottie-web could not load fails in `parse` before an animation exists, and the player shows the fallback. |
| `isLoaded`, `currentFrame` | `Item::is_loaded`, `Item::current_frame` |
| `resize()`, `play()`, `pause()` | `Item::resize`, `Item::play`, `Item::pause` |
| `goToAndStop(frame, true)` | `Item::go_to_and_stop` |
| `destroy()` | `Item::destroy` |
| the `requestAnimationFrame` loop of `animationManager` | `Manager`, `Player::on_frame(now)`, `Host::request_frame`, `Host::cancel_frame` |

## The subset

`parse` accepts shape layers (`ty` 4) and precomposition layers (`ty` 0) with static properties:
the transform (`a`, `p`, `s`, `r`, `sk`, `sa`, `o`), the in point, out point, start time and
stretch of a layer, and blend mode 0. Inside a shape layer it accepts groups (`gr`), bezier paths
(`sh`), fills (`fl`, with a fill rule and opacity), the group transform (`tr`) and merge paths
(`mm`). Merge paths are read and have no effect, as in the canvas renderer of lottie-web.

Everything else is a finding, and `parse` fails: animated properties, expressions, strokes,
gradients, rectangles, ellipses, stars, trim paths, repeaters and the other modifiers, masks,
mattes, effects, layer styles, time remapping, parenting, 3D layers, other layer types, text,
images, other blend modes and any key the reader does not know.

## Tools

The scan lists what each file uses and fails on anything the player lacks.

```sh
cargo xtask lottie-scan                      # every static/lottie/*.json
cargo xtask lottie-scan path/to/a.json ...   # the named files
```

`hourglass.json` is not supported (animated properties, strokes, ellipses, rectangles, parenting).
No page loads it, so it is in `ALLOWED` in `xtask/src/lottie_scan.rs` with the reason, and the
scan reports it without failing. The scan checks the list both ways. It fails for a listed file
that a page names, and for a listed file that has become supported. `sprout.json` and the five
owner files (`checkmark`, `confetti`, `fireworks`, `shapes`, `windows`) are supported.

The parity tool draws every frame with `lottie.min.js` and with the Rust player in Chromium and
WebKit, and compares the pixels.

```sh
node tools/lottie-parity/run.mjs                  # full run, every file, size, palette and dpr
node tools/lottie-parity/run.mjs --exact          # fail on any differing pixel
node tools/lottie-parity/run.mjs --browsers webkit --files sprout --sample 12
```

It installs `playwright-core` in `/private/tmp/aiia-lottie-parity`, never in the repository. It
finds the browsers in the Playwright cache, or `--install-browsers` downloads them. The five owner
files are read from `AIIA_MAIN_TREE` (default `../../ai-intervention-agent`) and never copied. The
header of `tools/lottie-parity/run.mjs` lists every option and environment variable. The pass mark
is the one of `parity-checklist.md` section 1: at most 0.1 percent of the pixels of a frame differ
by more than 48 in any channel.

The tool also mounts a `WebPlayer` on a test page and sends it the events of the page (blur,
interaction, theme change, a failed fetch, retire, reactivate, drop). It checks the canvas, the
ambient class, the rebuild, that a paused animation keeps its frame across a theme change, the
fallback SVG and that nothing is left after the drop. That is 23 steps in each browser.

## Size

`tools/lottie-parity/probe` is the player, its glue and two exports, built with `release-wasm`,
`wasm-bindgen --target web`, `wasm-opt -Oz` and `brotli -q 11`.

| Step | Bytes |
| --- | --- |
| `cargo build --profile release-wasm` | 1,115,717 |
| after `wasm-bindgen` | 141,676 |
| after `wasm-opt -Oz` | 130,403 |
| brotli | 52,630 |
| glue script, raw and brotli | 27,638 and 5,256 |

About 32 KB of the 85 KB of code is this crate. `serde_json` is 14 KB, `compiler_builtins` 9 KB and
the allocator 7 KB. A page that already links those pays only the share of this crate and the glue,
which is roughly 13 to 20 KB brotli plus 5 KB of glue script. `lottie.min.js` is 63,677 bytes brotli.

Do not format an `f64` in a `wasm32` build. `core::fmt::float` costs 10 KB.

## Where the page calls

| Place | JS call | Rust |
| --- | --- | --- |
| `app.js` `showNoContentPage`, `showContentPage` | `_syncHourglassPlayback()` | `WebPlayer::sync_playback` |
| `app.js` `renderClosedTerminalState` | `retireHourglassAnimation()` | `WebPlayer::retire` |
| `app.js` `leaveClosedTerminalState` | empties the container, clears the retired flag, `initHourglassAnimation()` | `WebPlayer::reactivate`, which does all three |
| `app.js` `initializeApp` | `initHourglassAnimation()` | `WebPlayer::init` |
| `image-upload.js` `cleanupOnPageExit` | destroys `hourglassAnimation` and empties the container | nothing: the player's `pagehide` handler does the same |
| `theme.js` | dispatches `theme-changed` on `window` | nothing: `WebPlayer` listens |
| `templates/web_ui.html` | `<div id="hourglass-lottie">`, `lottie.min.js` script tag, `AIIA_LOTTIE_JS_URL` | keep the div. Drop the script tag and the URL variable, and `lottie_min_version` with them. |

## Rust additions

`Player`, `Host`, `Timer`, `FALLBACK_SVG`, `Item`, `Options`, `Manager`, `Clock`, `Tick`,
`Renderer`, `Canvas2d`, `RecordingCanvas`, `Call`, `FillRule`, `Palette`, `ParseError`, `parse`,
`parse_value`, `analyze`, `analyze_text`, `Report`, `Finding`, `web::{WebCanvas, WebHost,
WebPlayer, WebError}`.

## Evidence

| What | Where |
| --- | --- |
| Canvas calls of lottie-web: 57 cases, 367 steps, 17,799 calls, plus one SHA-256 per step for the five owner files (269 steps) | `contract/vectors/ui_lottie_draw.json.gz`, `tests/vectors_draw.rs`, recorder `tools/golden/js/lottie_draw.mjs` |
| The real `app.js` and `lottie.min.js` in a fake browser: 34 cases, 231 steps, compared event by event | `contract/vectors/ui_lottie_player.json`, `tests/vectors_player.rs`, recorder `tools/golden/js/lottie_player.mjs` |
| `rgb()` colour strings of lottie-web | `tests/colors.rs` |
| One small file per unsupported feature (46 feature names) | `tests/scan_features.rs` |
| Pixels in two real browsers | `tools/lottie-parity/run.mjs` |

To record the vectors again, run `node tools/golden/js/lottie_draw.mjs` and
`node tools/golden/js/lottie_player.mjs` from the repository root. Both write the same bytes on a
second run. The draw recorder reads the five owner files from `AIIA_MAIN_TREE`. When they are not
there, it keeps the digests that the vector file already holds.
