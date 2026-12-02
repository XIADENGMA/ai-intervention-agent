//! The browser side of the player: a canvas, the page's events and the frame loop.
//!
//! [`WebCanvas`] draws on a `CanvasRenderingContext2D`. [`WebPlayer`] mounts the sprout of the
//! no-task page. It finds `#hourglass-lottie`, listens to the events that `app.js` listens to,
//! and gives them to the [`Player`](crate::Player), whose rules are tested on the build machine.
//!
//! Every listener, timer, observer and frame request is a guard that undoes itself on drop, so
//! dropping a [`WebPlayer`] leaves nothing behind. No closure is leaked.
//!
//! The browser calls in here are the thin edge. A test in a real browser (the parity tool of
//! `tools/lottie-parity`) covers them, because the build machine has no canvas.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{
    AddEventListenerOptions, CanvasRenderingContext2d, CanvasWindingRule, Document, Event,
    EventTarget, HtmlCanvasElement, HtmlElement, ResizeObserver, Window,
};

use crate::canvas::{Canvas2d, FillRule};
use crate::parse::Palette;
use crate::player::{AMBIENT_PAUSED_CLASS, CONTAINER_ID, Host, Player, Timer};

/// Something in the browser that the player needs is missing or refused.
#[derive(Debug, thiserror::Error)]
pub enum WebError {
    /// There is no `window` or no `document`: the code does not run in a page.
    #[error("there is no window or document")]
    NoDocument,
    /// A browser call threw.
    #[error("the browser refused: {0}")]
    Browser(String),
}

fn refused(value: &JsValue) -> WebError {
    WebError::Browser(
        value
            .as_string()
            .or_else(|| {
                js_sys::JSON::stringify(value)
                    .ok()
                    .and_then(|text| text.as_string())
            })
            .unwrap_or_else(|| "an error".to_owned()),
    )
}

/// A canvas element and its 2D context.
pub struct WebCanvas {
    canvas: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
}

impl WebCanvas {
    /// Draw on this canvas element.
    ///
    /// # Errors
    ///
    /// [`WebError::Browser`] when the canvas has no 2D context.
    pub fn new(canvas: HtmlCanvasElement) -> Result<Self, WebError> {
        let context = canvas
            .get_context("2d")
            .map_err(|error| refused(&error))?
            .and_then(|context| context.dyn_into::<CanvasRenderingContext2d>().ok())
            .ok_or_else(|| WebError::Browser("the canvas has no 2d context".to_owned()))?;
        Ok(Self { canvas, context })
    }

    /// The element.
    #[must_use]
    pub fn element(&self) -> &HtmlCanvasElement {
        &self.canvas
    }
}

impl Canvas2d for WebCanvas {
    fn set_size(&mut self, width: f64, height: f64) {
        // `canvas.width = x` reads the number as an unsigned long: the integer part.
        self.canvas.set_width(width as u32);
        self.canvas.set_height(height as u32);
    }

    fn save(&mut self) {
        self.context.save();
    }

    fn restore(&mut self) {
        self.context.restore();
    }

    fn set_transform(&mut self, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) {
        let _ = self.context.set_transform(a, b, c, d, e, f);
    }

    fn begin_path(&mut self) {
        self.context.begin_path();
    }

    fn close_path(&mut self) {
        self.context.close_path();
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.context.move_to(x, y);
    }

    fn line_to(&mut self, x: f64, y: f64) {
        self.context.line_to(x, y);
    }

    fn bezier_curve_to(&mut self, c1x: f64, c1y: f64, c2x: f64, c2y: f64, x: f64, y: f64) {
        self.context.bezier_curve_to(c1x, c1y, c2x, c2y, x, y);
    }

    fn rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.context.rect(x, y, width, height);
    }

    fn clip(&mut self) {
        self.context.clip();
    }

    fn fill(&mut self, rule: FillRule) {
        self.context.fill_with_canvas_winding_rule(match rule {
            FillRule::NonZero => CanvasWindingRule::Nonzero,
            FillRule::EvenOdd => CanvasWindingRule::Evenodd,
        });
    }

    fn clear_rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.context.clear_rect(x, y, width, height);
    }

    fn set_fill_style(&mut self, css: &str) {
        self.context.set_fill_style_str(css);
    }

    fn set_global_alpha(&mut self, alpha: f64) {
        self.context.set_global_alpha(alpha);
    }

    fn set_composite_operation(&mut self, operation: &str) {
        // An empty string is not a composite operation. The canvas keeps what it had.
        let _ = self.context.set_global_composite_operation(operation);
    }
}

type Shared = Rc<RefCell<Player<WebHost>>>;

/// Run `action` on the player, unless the player is gone or is running another call. A call that
/// the player makes on its host and that comes back with an event of its own must not get here
/// before the first call returns, and the host methods below never do that.
fn with_player(weak: &Weak<RefCell<Player<WebHost>>>, action: impl FnOnce(&mut Player<WebHost>)) {
    if let Some(shared) = weak.upgrade()
        && let Ok(mut player) = shared.try_borrow_mut()
    {
        action(&mut player);
    }
}

/// An event listener that removes itself.
struct Listener {
    target: EventTarget,
    name: &'static str,
    capture: bool,
    closure: Closure<dyn FnMut(Event)>,
}

impl Listener {
    fn add(
        target: &EventTarget,
        name: &'static str,
        capture: bool,
        handler: impl FnMut(Event) + 'static,
    ) -> Result<Self, WebError> {
        let closure = Closure::<dyn FnMut(Event)>::new(handler);
        if capture {
            let options = AddEventListenerOptions::new();
            options.set_capture(true);
            options.set_passive(true);
            target
                .add_event_listener_with_callback_and_add_event_listener_options(
                    name,
                    closure.as_ref().unchecked_ref(),
                    &options,
                )
                .map_err(|error| refused(&error))?;
        } else {
            target
                .add_event_listener_with_callback(name, closure.as_ref().unchecked_ref())
                .map_err(|error| refused(&error))?;
        }
        Ok(Self {
            target: target.clone(),
            name,
            capture,
            closure,
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback_and_bool(
            self.name,
            self.closure.as_ref().unchecked_ref(),
            self.capture,
        );
    }
}

/// A `setTimeout` that clears itself.
struct TimerGuard {
    window: Window,
    id: i32,
    _closure: Closure<dyn FnMut()>,
}

impl Drop for TimerGuard {
    fn drop(&mut self) {
        self.window.clear_timeout_with_handle(self.id);
    }
}

/// A `ResizeObserver` that disconnects itself.
struct ObserverGuard {
    observer: ResizeObserver,
    _closure: Closure<dyn FnMut(js_sys::Array, ResizeObserver)>,
}

impl Drop for ObserverGuard {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

/// The page around the player.
pub struct WebHost {
    window: Window,
    document: Document,
    weak: Weak<RefCell<Player<WebHost>>>,
    request_data: Rc<dyn Fn()>,
    frame: Option<i32>,
    frame_closure: Closure<dyn FnMut(f64)>,
    timers: Vec<(Timer, TimerGuard)>,
    observer: Option<ObserverGuard>,
}

impl WebHost {
    fn new(
        window: Window,
        document: Document,
        weak: Weak<RefCell<Player<WebHost>>>,
        request_data: Rc<dyn Fn()>,
    ) -> Self {
        let for_frame = weak.clone();
        let frame_closure = Closure::<dyn FnMut(f64)>::new(move |now: f64| {
            with_player(&for_frame, |player| {
                player.host_mut().frame = None;
                player.on_frame(now);
            });
        });
        Self {
            window,
            document,
            weak,
            request_data,
            frame: None,
            frame_closure,
            timers: Vec::new(),
            observer: None,
        }
    }

    fn container_element(&self) -> Option<HtmlElement> {
        self.document
            .get_element_by_id(CONTAINER_ID)
            .and_then(|element| element.dyn_into::<HtmlElement>().ok())
    }

    /// Drop the guard of `timer`, which clears it if it has not fired.
    fn forget_timer(&mut self, timer: Timer) {
        self.timers.retain(|(started, _)| *started != timer);
    }
}

impl Host for WebHost {
    type Canvas = WebCanvas;

    fn page_hidden(&self) -> bool {
        self.document.hidden()
    }

    fn palette(&self) -> Palette {
        let light = self
            .document
            .document_element()
            .and_then(|root| root.get_attribute("data-theme"))
            .is_some_and(|theme| theme == "light");
        if light { Palette::Light } else { Palette::Dark }
    }

    fn container(&self) -> Option<(f64, f64)> {
        self.container_element().map(|element| {
            (
                f64::from(element.offset_width()),
                f64::from(element.offset_height()),
            )
        })
    }

    fn device_pixel_ratio(&self) -> f64 {
        // lottie-web reads `window.devicePixelRatio || 1`: zero and NaN count as one.
        let ratio = self.window.device_pixel_ratio();
        if ratio == 0.0 || ratio.is_nan() {
            1.0
        } else {
            ratio
        }
    }

    fn new_canvas(&mut self) -> Option<WebCanvas> {
        let container = self.container_element()?;
        container.set_text_content(Some(""));
        let canvas = self
            .document
            .create_element("canvas")
            .ok()?
            .dyn_into::<HtmlCanvasElement>()
            .ok()?;
        // The canvas fills the container, as lottie-web's canvas does.
        let style = canvas.style();
        let _ = style.set_property("width", "100%");
        let _ = style.set_property("height", "100%");
        let _ = style.set_property("transform-origin", "0px 0px 0px");
        container.append_child(&canvas).ok()?;
        WebCanvas::new(canvas).ok()
    }

    fn clear_container(&mut self) {
        if let Some(container) = self.container_element() {
            container.set_text_content(Some(""));
        }
    }

    fn show_fallback(&mut self, svg: &str) {
        if let Some(container) = self.container_element() {
            container.set_text_content(Some(""));
            container.set_inner_html(svg);
        }
    }

    fn set_ambient_paused(&mut self, paused: bool) {
        if let Some(root) = self.document.document_element() {
            let classes = root.class_list();
            let _ = if paused {
                classes.add_1(AMBIENT_PAUSED_CLASS)
            } else {
                classes.remove_1(AMBIENT_PAUSED_CLASS)
            };
        }
    }

    fn request_data(&mut self) {
        (self.request_data)();
    }

    fn observe_container(&mut self) -> bool {
        let has_observer =
            js_sys::Reflect::has(&js_sys::global(), &JsValue::from_str("ResizeObserver"))
                .unwrap_or(false);
        let Some(container) = self.container_element().filter(|_| has_observer) else {
            return false;
        };
        let weak = self.weak.clone();
        let closure = Closure::<dyn FnMut(js_sys::Array, ResizeObserver)>::new(
            move |_entries: js_sys::Array, _observer: ResizeObserver| {
                with_player(&weak, Player::on_container_resized);
            },
        );
        let Ok(observer) = ResizeObserver::new(closure.as_ref().unchecked_ref()) else {
            return false;
        };
        observer.observe(&container);
        self.observer = Some(ObserverGuard {
            observer,
            _closure: closure,
        });
        true
    }

    fn unobserve_container(&mut self) {
        self.observer = None;
    }

    fn start_timer(&mut self, timer: Timer, delay_ms: u32) {
        let weak = self.weak.clone();
        let closure = Closure::<dyn FnMut()>::new(move || {
            with_player(&weak, |player| {
                // A timer that has fired is over. Its guard goes now, not when the player does,
                // so a page that changes theme a thousand times keeps no thousand closures.
                // wasm-bindgen lets a closure be dropped while it runs.
                player.host_mut().forget_timer(timer);
                player.on_timer(timer);
            });
        });
        let id = self
            .window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                i32::try_from(delay_ms).unwrap_or(i32::MAX),
            );
        if let Ok(id) = id {
            self.forget_timer(timer);
            self.timers.push((
                timer,
                TimerGuard {
                    window: self.window.clone(),
                    id,
                    _closure: closure,
                },
            ));
        }
    }

    fn clear_timer(&mut self, timer: Timer) {
        self.forget_timer(timer);
    }

    fn request_frame(&mut self) {
        if self.frame.is_some() {
            return;
        }
        self.frame = self
            .window
            .request_animation_frame(self.frame_closure.as_ref().unchecked_ref())
            .ok();
    }

    fn cancel_frame(&mut self) {
        if let Some(id) = self.frame.take() {
            let _ = self.window.cancel_animation_frame(id);
        }
    }
}

/// The sprout of the no-task page, mounted in the browser.
pub struct WebPlayer {
    // The listeners go first, so that no event reaches a player that is being dropped.
    _listeners: Vec<Listener>,
    player: Shared,
}

impl WebPlayer {
    /// Listen to the events of the page and make the player. It does not start: call
    /// [`WebPlayer::init`].
    ///
    /// `request_data` is called when the player needs the text of the animation. It must fetch
    /// [`ANIMATION_URL`](crate::player::ANIMATION_URL) without answering before it returns, and
    /// then call [`WebPlayer::data_loaded`] with the text, or with `None` when the fetch failed.
    ///
    /// # Errors
    ///
    /// [`WebError::NoDocument`] outside a page, [`WebError::Browser`] when a listener is refused.
    pub fn mount(request_data: impl Fn() + 'static) -> Result<Self, WebError> {
        let window = web_sys::window().ok_or(WebError::NoDocument)?;
        let document = window.document().ok_or(WebError::NoDocument)?;
        let request: Rc<dyn Fn()> = Rc::new(request_data);
        let player: Shared = Rc::new_cyclic(|weak| {
            RefCell::new(Player::new(WebHost::new(
                window.clone(),
                document.clone(),
                weak.clone(),
                request,
            )))
        });
        let weak = Rc::downgrade(&player);
        let mut listeners = Vec::new();
        let on_window =
            |name: &'static str, capture: bool, action: fn(&mut Player<WebHost>, &Event)| {
                let weak = weak.clone();
                Listener::add(window.as_ref(), name, capture, move |event| {
                    with_player(&weak, |player| action(player, &event));
                })
            };
        listeners.push(on_window("pagehide", false, |p, _| p.on_pagehide())?);
        listeners.push(on_window("pageshow", false, |p, event| {
            let persisted = js_sys::Reflect::get(event, &JsValue::from_str("persisted"))
                .ok()
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            p.on_pageshow(persisted);
        })?);
        listeners.push(on_window("blur", false, |p, _| p.on_blur())?);
        listeners.push(on_window("focus", false, |p, _| p.on_focus())?);
        listeners.push(on_window("pointerdown", true, |p, _| p.on_interaction())?);
        listeners.push(on_window("keydown", true, |p, _| p.on_interaction())?);
        listeners.push(on_window("theme-changed", false, |p, _| {
            p.on_theme_changed()
        })?);
        let for_document = weak.clone();
        listeners.push(Listener::add(
            document.as_ref(),
            "visibilitychange",
            false,
            move |_| {
                with_player(&for_document, Player::on_visibility_change);
            },
        )?);
        Ok(Self {
            _listeners: listeners,
            player,
        })
    }

    fn with(&self, action: impl FnOnce(&mut Player<WebHost>)) {
        with_player(&Rc::downgrade(&self.player), action);
    }

    /// `initHourglassAnimation`: start, or bring the running animation up to date.
    pub fn init(&self) {
        self.with(Player::init);
    }

    /// The answer to `request_data`.
    pub fn data_loaded(&self, text: Option<&str>) {
        self.with(|player| player.data_loaded(text));
    }

    /// `_syncHourglassPlayback`: the page shows or hides the no-task state.
    pub fn sync_playback(&self) {
        self.with(Player::sync_playback);
    }

    /// `retireHourglassAnimation`: the page shows the closed state.
    pub fn retire(&self) {
        self.with(Player::retire);
    }

    /// The page leaves the closed state.
    pub fn reactivate(&self) {
        self.with(Player::reactivate);
    }
}
