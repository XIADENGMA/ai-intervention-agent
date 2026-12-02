//! The WebAssembly side of the pixel parity tool.
//!
//! The tool draws one frame with lottie-web and the same frame with this module, on canvases of
//! the same size, and compares the pixels. [`Probe`] is the player on a canvas that the test page
//! made. [`Mounted`] is the player that the page ships, mounted on `#hourglass-lottie`, for the
//! smoke test of the browser glue.
//!
//! The crate is empty on the host: it exists for `wasm32-unknown-unknown`.
#![cfg(target_arch = "wasm32")]

use aiia_ui_lottie::web::{WebCanvas, WebPlayer};
use aiia_ui_lottie::{Item, Manager, Options, Palette, parse};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

fn error(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

/// One animation on one canvas. The page asks for a frame and reads the pixels.
#[wasm_bindgen]
pub struct Probe {
    item: Item<WebCanvas>,
    manager: Manager,
}

#[wasm_bindgen]
impl Probe {
    /// Load `text` on `canvas`. `width` and `height` are the size of the container in CSS pixels.
    ///
    /// # Errors
    ///
    /// The text is not a supported animation, or the canvas has no 2D context.
    #[wasm_bindgen(constructor)]
    pub fn new(
        text: &str,
        dark: bool,
        canvas: HtmlCanvasElement,
        width: f64,
        height: f64,
        dpr: f64,
    ) -> Result<Probe, JsError> {
        let palette = if dark { Palette::Dark } else { Palette::Light };
        let animation = parse(text, palette).map_err(error)?;
        let canvas = WebCanvas::new(canvas).map_err(error)?;
        let mut manager = Manager::new();
        let options = Options {
            looping: false,
            autoplay: false,
        };
        let item = Item::load(
            animation,
            canvas,
            dpr,
            (width, height),
            options,
            &mut manager,
        );
        Ok(Self { item, manager })
    }

    /// The number of frames of the animation.
    #[must_use]
    pub fn total_frames(&self) -> f64 {
        self.item.clock().total_frames()
    }

    /// `goToAndStop(frame, true)`: draw this frame.
    pub fn go_to_frame(&mut self, frame: f64) {
        self.item.go_to_and_stop(&mut self.manager, frame, true);
    }

    /// The container changed size: size the bitmap again and redraw.
    pub fn resize(&mut self, width: f64, height: f64) {
        self.item.resize((width, height));
    }
}

/// The player of the no-task page. Dropping it removes everything that it added to the page.
#[wasm_bindgen]
pub struct Mounted {
    player: WebPlayer,
}

#[wasm_bindgen]
impl Mounted {
    /// Mount the player. `request` is called when the player needs the animation text. The page
    /// then fetches it and calls [`Mounted::data_loaded`].
    ///
    /// # Errors
    ///
    /// There is no page, or the browser refused a listener.
    #[wasm_bindgen(constructor)]
    pub fn new(request: js_sys::Function) -> Result<Mounted, JsError> {
        let player = WebPlayer::mount(move || {
            let _ = request.call0(&JsValue::NULL);
        })
        .map_err(error)?;
        Ok(Self { player })
    }

    /// `initHourglassAnimation`.
    pub fn init(&self) {
        self.player.init();
    }

    /// The answer to `request`: the text, or nothing when the fetch failed.
    pub fn data_loaded(&self, text: Option<String>) {
        self.player.data_loaded(text.as_deref());
    }

    /// The page shows or hides the no-task state.
    pub fn sync_playback(&self) {
        self.player.sync_playback();
    }

    /// The page shows the closed state.
    pub fn retire(&self) {
        self.player.retire();
    }

    /// The page leaves the closed state.
    pub fn reactivate(&self) {
        self.player.reactivate();
    }
}
