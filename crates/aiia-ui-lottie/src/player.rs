//! The sprout of the no-task page: the Lottie parts of `app.js` lines 153-603.
//!
//! [`Player`] is a state machine. The page tells it what happened by calling a method: the page
//! was hidden, the window lost focus, the theme changed, a frame came, the data arrived. It acts
//! through the [`Host`]: it asks for a canvas, a timer, a frame or a fetch. It reads no clock and
//! no DOM, so a fake host tests every rule on the build machine, and the same rules drive the
//! browser through the `web` module.
//!
//! The rules are the ones of `app.js`:
//!
//! - The animation loops and plays only while the page is shown, the window is in front and the
//!   container has a size. Otherwise it pauses where it is. It is never destroyed for that.
//! - The window counts as in front until a blur says otherwise. A page that is shown again, a
//!   click, a key press or a restore from the back and forward cache puts it in front again.
//! - The colors are baked into the parsed animation. A theme change rebuilds the animation 50 ms
//!   later, keeps the frame, and does nothing when the palette is the same.
//! - The player waits for one answer at a time. An answer that comes after the animation was
//!   disposed is dropped, and a later start takes over the wait.
//! - When the data does not load or does not parse, an inline SVG takes the place of the canvas.

use serde::de::IgnoredAny;

use crate::canvas::Canvas2d;
use crate::clock::Manager;
use crate::item::{Item, Options};
use crate::parse::{Palette, parse};

/// The six empty-state loops, sprout first. Matches `HOURGLASS_ANIMATION_URLS` of the old page.
pub const ANIMATION_URLS: &[&str] = &[
    "/static/lottie/sprout.json",
    "/static/lottie/confetti.json",
    "/static/lottie/fireworks.json",
    "/static/lottie/shapes.json",
    "/static/lottie/windows.json",
    "/static/lottie/checkmark.json",
];

/// `HOURGLASS_ANIMATION_URL`: the sprout, still the fallback and the default fetch target.
pub const ANIMATION_URL: &str = ANIMATION_URLS[0];

/// `HOURGLASS_LAST_PICK_KEY`: `localStorage` key for the URL shown last on the no-task page.
pub const LAST_PICK_KEY: &str = "aiia-no-task-animation";

/// `_pickHourglassIndex(previous)`: pick an index in `0..ANIMATION_URLS.len()`, never equal to
/// `previous` when that value is a valid index. `random` is in `[0, 1)` like `Math.random()`.
pub fn pick_index(previous: Option<usize>, random: f64) -> usize {
    let count = ANIMATION_URLS.len();
    if count < 2 {
        return 0;
    }
    let skip = previous.is_some_and(|index| index < count);
    let previous = previous.unwrap_or(usize::MAX);
    let random = if (0.0..1.0).contains(&random) {
        random
    } else {
        0.0
    };
    let span = if skip { count - 1 } else { count };
    let index = (random * span as f64).floor() as usize;
    if skip && index >= previous {
        index + 1
    } else {
        index
    }
}

/// Index of `url` in [`ANIMATION_URLS`], or `None` when it is not one of the six.
pub fn index_of_url(url: &str) -> Option<usize> {
    ANIMATION_URLS.iter().position(|entry| *entry == url)
}

/// The id of the element that holds the animation.
pub const CONTAINER_ID: &str = "hourglass-lottie";

/// `AMBIENT_PAUSED_CLASS`: the class on `<html>` that stops the CSS loops of the page.
pub const AMBIENT_PAUSED_CLASS: &str = "aiia-ambient-paused";

/// The wait between `theme-changed` and the rebuild, in milliseconds. Several events in a row
/// make one rebuild.
pub const THEME_REBUILD_DELAY_MS: u32 = 50;

/// The markup of `renderSproutFallback`, byte for byte.
pub const FALLBACK_SVG: &str = r#"
      <svg
        width="48"
        height="48"
        viewBox="0 0 48 48"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        aria-hidden="true"
        style="display:block; width:48px; height:48px;"
      >
        <style>
          @keyframes sproutGrow {
            0%   { transform: translateY(6px) scale(0.86); opacity: 0.65; }
            50%  { transform: translateY(0px) scale(1);    opacity: 1; }
            100% { transform: translateY(6px) scale(0.86); opacity: 0.65; }
          }
          @keyframes leafWiggle {
            0%,100% { transform: rotate(-6deg); }
            50%     { transform: rotate(6deg); }
          }
          .sprout-root { transform-origin: 24px 42px; animation: sproutGrow 1.6s ease-in-out infinite; }
          .leaf-left  { transform-origin: 18px 18px; animation: leafWiggle 1.6s ease-in-out infinite; }
          .leaf-right { transform-origin: 30px 18px; animation: leafWiggle 1.6s ease-in-out infinite reverse; }
        </style>
        <g class="sprout-root">
          <path d="M24 42V20" stroke="currentColor" stroke-width="3" stroke-linecap="round"/>
          <path class="leaf-left" d="M24 22C19 22 15 19 14 15C18 15 22 17 24 20" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
          <path class="leaf-right" d="M24 22C29 22 33 19 34 15C30 15 26 17 24 20" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
          <path d="M18 44C20 40 28 40 30 44" stroke="currentColor" stroke-width="3" stroke-linecap="round"/>
        </g>
      </svg>
    "#;

/// A timer that the player asks the host for. The host calls [`Player::on_timer`] with the same
/// value when it elapses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Timer {
    /// The `DOMLoaded` event of lottie-web, which it sends from a zero timeout. The number says
    /// which animation it belongs to, so that a rebuilt animation ignores the old one's.
    Loaded(u64),
    /// The wait before a theme change rebuilds the animation.
    ThemeRebuild,
}

/// What the player needs from the page around it.
pub trait Host {
    /// The canvas that the animation draws on.
    type Canvas: Canvas2d;

    /// `document.hidden`.
    fn page_hidden(&self) -> bool;

    /// The palette that the page wants: light when `data-theme` of `<html>` says `light`, dark in
    /// every other case.
    fn palette(&self) -> Palette;

    /// The container, as `document.getElementById("hourglass-lottie")` finds it: its
    /// `offsetWidth` and `offsetHeight`, or `None` when the page has no such element in it.
    fn container(&self) -> Option<(f64, f64)>;

    /// `window.devicePixelRatio`.
    fn device_pixel_ratio(&self) -> f64;

    /// Empty the container and put a new canvas in it. The canvas fills the container's box.
    /// `None` when the browser cannot make one: the player then shows the fallback.
    fn new_canvas(&mut self) -> Option<Self::Canvas>;

    /// `container.textContent = ""`. Destroying an animation empties its container too.
    fn clear_container(&mut self);

    /// `renderSproutFallback`: put `svg` ([`FALLBACK_SVG`]) in the emptied container.
    fn show_fallback(&mut self, svg: &str);

    /// Add or remove [`AMBIENT_PAUSED_CLASS`] on `<html>`.
    fn set_ambient_paused(&mut self, paused: bool);

    /// Start the fetch of [`ANIMATION_URL`]. The answer goes to [`Player::data_loaded`], not
    /// before this call returns.
    fn request_data(&mut self);

    /// Watch the container's size, and call [`Player::on_container_resized`] when it changes.
    /// Returns false when the browser cannot. The player ends an earlier watch with
    /// [`Host::unobserve_container`] first, so a host never has two.
    fn observe_container(&mut self) -> bool;

    /// End the watch of the container.
    fn unobserve_container(&mut self);

    /// Call [`Player::on_timer`] with `timer` after `delay_ms`.
    fn start_timer(&mut self, timer: Timer, delay_ms: u32);

    /// Cancel a timer that has not fired.
    fn clear_timer(&mut self, timer: Timer);

    /// `requestAnimationFrame`: call [`Player::on_frame`] with the time of the next frame.
    fn request_frame(&mut self);

    /// `cancelAnimationFrame`.
    fn cancel_frame(&mut self);
}

/// The sprout of the no-task page.
#[derive(Debug)]
pub struct Player<H: Host> {
    host: H,
    manager: Manager,
    item: Option<Item<H::Canvas>>,
    /// Counts the animations made, to tell their `Loaded` timers apart.
    generation: u64,
    loaded_timer: Option<u64>,
    /// `_hourglassPalette`: the palette of the live animation.
    palette: Option<Palette>,
    /// `_hourglassDataText`.
    data: Option<String>,
    /// `_hourglassDataPromise !== null`.
    data_requested: bool,
    /// An `init` waits for the data. The page keeps one promise for it, so a flag is enough.
    waiting: bool,
    /// `_hourglassLifecycleDisposed`.
    disposed: bool,
    /// `_hourglassLifecycleRetired`.
    retired: bool,
    /// `_ambientWindowFocused`.
    focused: bool,
    /// `_hourglassLifecycleHandlersInstalled`.
    installed: bool,
    /// `_hourglassObserver !== null`.
    observing: bool,
    /// `_hourglassThemeTimer !== null`.
    theme_timer: bool,
    /// A frame request is out at the host.
    frame_requested: bool,
}

impl<H: Host> Player<H> {
    /// A player that has not started. Call [`Player::init`] to start it.
    #[must_use]
    pub fn new(host: H) -> Self {
        Self {
            host,
            manager: Manager::new(),
            item: None,
            generation: 0,
            loaded_timer: None,
            palette: None,
            data: None,
            data_requested: false,
            waiting: false,
            disposed: false,
            retired: false,
            focused: true,
            installed: false,
            observing: false,
            theme_timer: false,
            frame_requested: false,
        }
    }

    /// The host.
    #[must_use]
    pub fn host(&self) -> &H {
        &self.host
    }

    /// The host, to change what the player will see on its next call.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// The live animation, if there is one.
    #[must_use]
    pub fn item(&self) -> Option<&Item<H::Canvas>> {
        self.item.as_ref()
    }

    /// The live animation, to read the calls on its canvas.
    pub fn item_mut(&mut self) -> Option<&mut Item<H::Canvas>> {
        self.item.as_mut()
    }

    /// The frame manager, for reading its state.
    #[must_use]
    pub fn manager(&self) -> &Manager {
        &self.manager
    }

    /// Whether the player is waiting for a frame callback.
    #[must_use]
    pub fn frame_requested(&self) -> bool {
        self.frame_requested
    }

    /// `_ambientAnimationsPaused`: the page is hidden or the window is not in front.
    #[must_use]
    pub fn ambient_paused(&self) -> bool {
        self.host.page_hidden() || !self.focused
    }

    /// `initHourglassAnimation`: start the animation, or bring the running one up to date. The
    /// page calls it when it starts and whenever it shows the no-task state again.
    pub fn init(&mut self) {
        if !self.installed {
            self.installed = true;
            self.sync_ambient_class();
        }
        self.start();
        self.sync_frame_request();
    }

    fn start(&mut self) {
        if self.retired || self.host.page_hidden() || self.host.container().is_none() {
            return;
        }
        self.disposed = false;
        if self.item.is_some() {
            self.update_color();
            self.sync_playback_inner();
            return;
        }
        self.disconnect_observer();
        self.clear_theme_timer();
        if let Some(text) = self.data.clone() {
            self.waiting = false;
            self.create(&text);
        } else {
            self.waiting = true;
            if !self.data_requested {
                self.data_requested = true;
                self.host.request_data();
            }
        }
    }

    /// The answer to [`Host::request_data`]: the text of the animation, or `None` when the fetch
    /// failed. Text that is not JSON counts as a failure and is not kept, so that the next
    /// [`Player::init`] asks again.
    pub fn data_loaded(&mut self, text: Option<&str>) {
        self.data_requested = false;
        let text = text.filter(|text| serde_json::from_str::<IgnoredAny>(text).is_ok());
        if let Some(text) = text {
            self.data = Some(text.to_owned());
        }
        if std::mem::take(&mut self.waiting) && self.is_active() {
            match text {
                Some(text) => {
                    self.create(text);
                }
                None => self.host.show_fallback(FALLBACK_SVG),
            }
        }
        self.sync_frame_request();
    }

    /// The callback of the frame request, with the time of the frame in milliseconds.
    pub fn on_frame(&mut self, now: f64) {
        self.frame_requested = false;
        let Self { manager, item, .. } = self;
        manager.on_frame(now, |manager, delta| {
            if let Some(item) = item {
                item.advance_time(manager, delta);
            }
        });
        self.sync_frame_request();
    }

    /// A timer that the player started has elapsed.
    pub fn on_timer(&mut self, timer: Timer) {
        match timer {
            Timer::Loaded(generation) => {
                if self.loaded_timer == Some(generation) {
                    self.loaded_timer = None;
                    if self.item.is_some() && self.is_active() {
                        self.sync_playback_inner();
                    }
                }
            }
            Timer::ThemeRebuild => {
                self.theme_timer = false;
                if !self.disposed {
                    self.update_color();
                }
            }
        }
        self.sync_frame_request();
    }

    /// `visibilitychange` on the document.
    pub fn on_visibility_change(&mut self) {
        if self.host.page_hidden() {
            self.sync_ambient_animations();
        } else {
            // Chrome reports the window's focus after the page is shown again. Do not wait.
            self.focused = true;
            self.sync_ambient_class();
            self.init();
        }
        self.sync_frame_request();
    }

    /// `blur` on the window.
    pub fn on_blur(&mut self) {
        self.set_focused(false);
    }

    /// `focus` on the window.
    pub fn on_focus(&mut self) {
        self.set_focused(true);
    }

    /// `pointerdown` or `keydown`: whoever uses the page has it in front.
    pub fn on_interaction(&mut self) {
        self.set_focused(true);
    }

    /// `pagehide` on the window.
    pub fn on_pagehide(&mut self) {
        self.dispose();
        self.sync_frame_request();
    }

    /// `pageshow` on the window. Only a page restored from the back and forward cache needs work.
    pub fn on_pageshow(&mut self, persisted: bool) {
        if !persisted || self.host.page_hidden() {
            return;
        }
        self.focused = true;
        self.sync_ambient_class();
        self.init();
    }

    /// `theme-changed` on the window.
    pub fn on_theme_changed(&mut self) {
        self.clear_theme_timer();
        self.host
            .start_timer(Timer::ThemeRebuild, THEME_REBUILD_DELAY_MS);
        self.theme_timer = true;
    }

    /// The `ResizeObserver` of the container fired.
    pub fn on_container_resized(&mut self) {
        self.sync_playback();
    }

    /// `_syncHourglassPlayback`: play when the page is shown, the window is in front and the
    /// container has a size, pause otherwise. The page calls it when it shows or hides the
    /// no-task state.
    pub fn sync_playback(&mut self) {
        self.sync_playback_inner();
        self.sync_frame_request();
    }

    /// `retireHourglassAnimation`: stop for good, until [`Player::reactivate`]. The page does it
    /// when it shows the closed state.
    pub fn retire(&mut self) {
        self.retired = true;
        self.dispose();
        self.sync_frame_request();
    }

    /// The reverse of [`Player::retire`]: the page leaves the closed state, empties the
    /// container and starts again.
    pub fn reactivate(&mut self) {
        self.host.clear_container();
        self.retired = false;
        self.init();
    }

    fn set_focused(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        self.sync_ambient_animations();
        self.sync_frame_request();
    }

    fn sync_ambient_class(&mut self) {
        let paused = self.ambient_paused();
        self.host.set_ambient_paused(paused);
    }

    fn sync_ambient_animations(&mut self) {
        self.sync_ambient_class();
        self.sync_playback_inner();
    }

    /// `_isHourglassLifecycleActive`.
    fn is_active(&self) -> bool {
        !self.disposed && !self.host.page_hidden() && self.host.container().is_some()
    }

    fn sync_playback_inner(&mut self) {
        let shown = !self.ambient_paused();
        let container = self.host.container();
        let Some(item) = self.item.as_mut() else {
            return;
        };
        if !item.is_loaded() {
            return;
        }
        match container {
            Some(size) if shown && size.0 > 0.0 && size.1 > 0.0 => {
                item.resize(size);
                item.play(&mut self.manager);
            }
            _ => item.pause(&mut self.manager),
        }
    }

    /// `_createLottieAnimation`. Returns whether an animation was made.
    fn create(&mut self, text: &str) -> bool {
        if !self.is_active() {
            return false;
        }
        let palette = self.host.palette();
        let animation = match parse(text, palette) {
            Ok(animation) => animation,
            Err(_) => {
                self.destroy_item();
                self.host.show_fallback(FALLBACK_SVG);
                return false;
            }
        };
        self.destroy_item();
        let Some(canvas) = self.host.new_canvas() else {
            self.host.show_fallback(FALLBACK_SVG);
            return false;
        };
        let size = self.host.container().unwrap_or((0.0, 0.0));
        let dpr = self.host.device_pixel_ratio();
        self.item = Some(Item::load(
            animation,
            canvas,
            dpr,
            size,
            Options::default(),
            &mut self.manager,
        ));
        self.palette = Some(palette);
        self.generation += 1;
        self.loaded_timer = Some(self.generation);
        self.host.start_timer(Timer::Loaded(self.generation), 0);
        self.observe_container();
        self.sync_playback_inner();
        true
    }

    /// `updateLottieAnimationColor`: rebuild the animation when the page's palette is not the
    /// one that it was made with, and keep the frame.
    fn update_color(&mut self) {
        let Some(item) = self.item.as_ref() else {
            return;
        };
        let Some(text) = self.data.clone() else {
            return;
        };
        if Some(self.host.palette()) == self.palette || self.host.container().is_none() {
            return;
        }
        let frame = item.current_frame();
        if !self.create(&text) {
            return;
        }
        if let Some(item) = self.item.as_mut() {
            item.go_to_and_stop(&mut self.manager, frame, true);
        }
        self.sync_playback_inner();
    }

    /// `destroyHourglassAnimation`. Destroying a lottie-web animation empties its container.
    fn destroy_item(&mut self) {
        if let Some(mut item) = self.item.take() {
            item.destroy(&mut self.manager);
            self.host.clear_container();
        }
        if let Some(generation) = self.loaded_timer.take() {
            self.host.clear_timer(Timer::Loaded(generation));
        }
        self.palette = None;
    }

    /// `_observeHourglassContainer`.
    fn observe_container(&mut self) {
        self.disconnect_observer();
        self.observing = self.host.observe_container();
    }

    /// `_disconnectHourglassObserver`.
    fn disconnect_observer(&mut self) {
        if self.observing {
            self.host.unobserve_container();
            self.observing = false;
        }
    }

    /// `_clearHourglassLifecycleTimers`.
    fn clear_theme_timer(&mut self) {
        if self.theme_timer {
            self.host.clear_timer(Timer::ThemeRebuild);
            self.theme_timer = false;
        }
    }

    /// `disposeHourglassAnimationLifecycle`.
    fn dispose(&mut self) {
        self.disposed = true;
        self.disconnect_observer();
        self.clear_theme_timer();
        self.destroy_item();
    }

    /// Keep one frame request out for as long as the manager wants one.
    fn sync_frame_request(&mut self) {
        if self.manager.wants_frame() && !self.frame_requested {
            self.frame_requested = true;
            self.host.request_frame();
        }
    }
}

impl<H: Host> Drop for Player<H> {
    /// Dropping a player ends everything it started: the animation, the watch of the container,
    /// the timers and the frame request.
    fn drop(&mut self) {
        self.dispose();
        if self.frame_requested {
            self.frame_requested = false;
            self.host.cancel_frame();
        }
    }
}

#[cfg(test)]
mod pick_tests {
    use super::{ANIMATION_URLS, index_of_url, pick_index};

    #[test]
    fn every_animation_but_the_previous_one_is_reachable() {
        let count = ANIMATION_URLS.len();
        for previous in 0..count {
            let mut seen = std::collections::BTreeSet::new();
            for step in 0..1000 {
                let random = step as f64 / 1000.0;
                let index = pick_index(Some(previous), random);
                assert!(
                    index < count,
                    "previous={previous} random={random} index={index}"
                );
                assert_ne!(index, previous);
                seen.insert(index);
            }
            let want: Vec<_> = (0..count).filter(|&i| i != previous).collect();
            assert_eq!(seen.into_iter().collect::<Vec<_>>(), want);
        }
    }

    #[test]
    fn a_random_outside_the_unit_interval_still_picks_a_valid_index() {
        for bad in [f64::NAN, 1.0, 1.5, -1.0, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(pick_index(Some(2), bad), 0);
            assert_eq!(pick_index(None, bad), 0);
        }
    }

    #[test]
    fn an_invalid_previous_is_ignored() {
        for previous in [None, Some(6), Some(99)] {
            assert_eq!(pick_index(previous, 0.999), 5);
        }
    }

    #[test]
    fn index_of_url_matches_the_pool() {
        assert_eq!(index_of_url(ANIMATION_URLS[0]), Some(0));
        assert_eq!(index_of_url(ANIMATION_URLS[5]), Some(5));
        assert_eq!(index_of_url("/static/lottie/missing.json"), None);
    }
}
