//! One loaded animation on one canvas: `AnimationItem` of lottie-web without the events.

use crate::canvas::Canvas2d;
use crate::clock::{Clock, Tick};
use crate::model::Animation;
use crate::render::Renderer;

/// The options of `lottie.loadAnimation` that the page uses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Options {
    /// `loop`.
    pub looping: bool,
    /// `autoplay`.
    pub autoplay: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            looping: true,
            autoplay: true,
        }
    }
}

/// An animation, its canvas and its clock.
#[derive(Debug)]
pub struct Item<C: Canvas2d> {
    renderer: Renderer,
    canvas: C,
    clock: Clock,
    destroyed: bool,
}

impl<C: Canvas2d> Item<C> {
    /// `lottie.loadAnimation({ renderer: "canvas", animationData, ... })`.
    ///
    /// `size` is the size of the container in CSS pixels, `dpr` the device pixel ratio at this
    /// moment. The canvas is sized, the first frame is drawn, and the animation plays when
    /// `autoplay` is set. When the clock needs a frame request, [`Item::wants_frame`] says so.
    pub fn load(
        animation: Animation,
        mut canvas: C,
        dpr: f64,
        size: (f64, f64),
        options: Options,
    ) -> Self {
        let clock = Clock::new(
            animation.frame_rate(),
            animation.in_point,
            animation.out_point,
            options.looping,
        );
        let mut renderer = Renderer::new(animation, dpr);
        renderer.update_container_size(&mut canvas, size.0, size.1);
        let mut item = Self {
            renderer,
            canvas,
            clock,
            destroyed: false,
        };
        let tick = item.clock.loaded();
        item.draw(tick);
        if options.autoplay {
            item.clock.play();
        }
        item
    }

    fn draw(&mut self, tick: Tick) {
        if let (Some(frame), false) = (tick.render, self.destroyed) {
            self.renderer.render_frame(&mut self.canvas, frame, false);
        }
    }

    /// `resize()`: size the bitmap from the container again and redraw.
    pub fn resize(&mut self, size: (f64, f64)) {
        if !self.destroyed {
            self.renderer
                .update_container_size(&mut self.canvas, size.0, size.1);
        }
    }

    /// `play()`.
    pub fn play(&mut self) {
        self.clock.play();
    }

    /// `pause()`.
    pub fn pause(&mut self) {
        self.clock.pause();
    }

    /// `goToAndStop(value, isFrame)`.
    pub fn go_to_and_stop(&mut self, value: f64, is_frame: bool) {
        let tick = self.clock.go_to_and_stop(value, is_frame);
        self.draw(tick);
    }

    /// The callback of the frame request, with the time of the frame in milliseconds.
    pub fn on_frame(&mut self, now: f64) {
        let tick = self.clock.on_frame(now);
        self.draw(tick);
    }

    /// `advanceTime(dt)` for tests that drive the clock by time steps.
    pub fn advance_time(&mut self, delta: f64) {
        let tick = self.clock.advance_time(delta);
        self.draw(tick);
    }

    /// `destroy()`: the animation stops and draws no more.
    pub fn destroy(&mut self) {
        self.clock.destroy();
        self.destroyed = true;
    }

    /// Whether a frame request is outstanding, see [`Clock::wants_frame`].
    #[must_use]
    pub fn wants_frame(&self) -> bool {
        self.clock.wants_frame()
    }

    /// `isPaused`.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.clock.is_paused()
    }

    /// `isLoaded`.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.clock.is_loaded()
    }

    /// `currentFrame`.
    #[must_use]
    pub fn current_frame(&self) -> f64 {
        self.clock.current_frame()
    }

    /// The clock, for reading its state.
    #[must_use]
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// The renderer, for reading its state.
    #[must_use]
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// The canvas.
    #[must_use]
    pub fn canvas(&self) -> &C {
        &self.canvas
    }

    /// The canvas, to change it.
    pub fn canvas_mut(&mut self) -> &mut C {
        &mut self.canvas
    }
}
