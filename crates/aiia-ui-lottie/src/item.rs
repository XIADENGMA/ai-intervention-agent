//! One loaded animation on one canvas: `AnimationItem` of lottie-web without the events.

use crate::canvas::Canvas2d;
use crate::clock::{Clock, Manager, Tick};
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
    /// `autoplay` is set. When the manager needs a frame request, [`Manager::wants_frame`] says
    /// so.
    pub fn load(
        animation: Animation,
        mut canvas: C,
        dpr: f64,
        size: (f64, f64),
        options: Options,
        manager: &mut Manager,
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
            item.clock.play(manager);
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
    pub fn play(&mut self, manager: &mut Manager) {
        self.clock.play(manager);
    }

    /// `pause()`.
    pub fn pause(&mut self, manager: &mut Manager) {
        self.clock.pause(manager);
    }

    /// `goToAndStop(value, isFrame)`.
    pub fn go_to_and_stop(&mut self, manager: &mut Manager, value: f64, is_frame: bool) {
        let tick = self.clock.go_to_and_stop(manager, value, is_frame);
        self.draw(tick);
    }

    /// `advanceTime(dt)`: the frame loop calls it with the time since the last frame.
    pub fn advance_time(&mut self, manager: &mut Manager, delta: f64) {
        let tick = self.clock.advance_time(manager, delta);
        self.draw(tick);
    }

    /// `destroy()`: the animation stops and draws no more.
    pub fn destroy(&mut self, manager: &mut Manager) {
        self.clock.destroy(manager);
        self.destroyed = true;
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
