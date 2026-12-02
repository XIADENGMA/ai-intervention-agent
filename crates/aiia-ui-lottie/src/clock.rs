//! The frame clock: `AnimationItem` timing and `animationManager` of lottie-web.
//!
//! Nothing here reads a clock or asks for a frame. The host tells the clock what time it is and
//! the clock says which frame to draw and whether a frame request is outstanding. That keeps the
//! rules testable with a fake clock.
//!
//! lottie-web shares one manager between all animations of a page: it counts the animations that
//! play, owns the single frame request and remembers the time of the last frame. [`Manager`] is
//! that part. A [`Clock`] is the timing of one animation and borrows the manager for every call
//! that plays, pauses or advances it. A page that rebuilds its animation keeps the manager, so
//! the new animation takes over a frame request that the old one left pending, as in lottie-web.

/// What a request for a frame will do when it fires.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    /// The first frame after the manager went idle only records the time. Nothing advances.
    Origin,
    /// Later frames advance the animations by the time since the last one.
    Tick,
}

/// `animationManager`: the frame loop that all animations of a page share.
#[derive(Clone, Copy, Debug, Default)]
pub struct Manager {
    init_time: f64,
    active: i64,
    pending: Option<Phase>,
}

impl Manager {
    /// A manager with no animation and no request.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a frame request is outstanding. The host keeps one request for as long as this is
    /// true and calls [`Manager::on_frame`] when it fires.
    #[must_use]
    pub fn wants_frame(&self) -> bool {
        self.pending.is_some()
    }

    /// The number of animations that play.
    #[must_use]
    pub fn playing(&self) -> i64 {
        self.active
    }

    /// `addPlayingCount`: an animation starts to play. A request starts when there is none.
    fn add_playing(&mut self) {
        self.active += 1;
        if self.active > 0 && self.pending.is_none() {
            self.pending = Some(Phase::Origin);
        }
    }

    /// `subtractPlayingCount`. A request that is already out stays until it fires.
    fn subtract_playing(&mut self) {
        self.active -= 1;
    }

    /// The callback of a frame request, with the time of the frame in milliseconds.
    ///
    /// `advance` is called with the time since the last frame when the frame advances the
    /// animations. It may pause an animation, which is why the manager decides about the next
    /// request only after it.
    pub fn on_frame(&mut self, now: f64, advance: impl FnOnce(&mut Manager, f64)) {
        match self.pending.take() {
            None => {}
            Some(Phase::Origin) => {
                self.init_time = now;
                self.pending = Some(Phase::Tick);
            }
            Some(Phase::Tick) => {
                advance(self, now - self.init_time);
                self.init_time = now;
                if self.active > 0 {
                    self.pending = Some(Phase::Tick);
                }
            }
        }
    }
}

/// The result of one call: the frame to draw, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tick {
    /// `currentFrame + firstFrame`, the number that goes to `renderFrame`.
    pub render: Option<f64>,
}

/// Timing state of one animation.
#[derive(Clone, Debug)]
pub struct Clock {
    total_frames: f64,
    first_frame: f64,
    frame_modifier: f64,
    looping: bool,
    play_count: i64,
    completed_loop: bool,
    is_paused: bool,
    is_loaded: bool,
    current_raw_frame: f64,
    current_frame: f64,
}

impl Clock {
    /// Timing for an animation with the given frame rate, in point and out point.
    ///
    /// `looping` is the `loop` option as a boolean. A count is not supported.
    #[must_use]
    pub fn new(frame_rate: f64, in_point: f64, out_point: f64, looping: bool) -> Self {
        let frame_mult = frame_rate / 1e3;
        Self {
            total_frames: (out_point - in_point).floor(),
            first_frame: crate::num::js_round(in_point),
            // `frameMult * playSpeed * playDirection` with both factors 1.
            frame_modifier: frame_mult * 1.0 * 1.0,
            looping,
            play_count: 0,
            completed_loop: false,
            is_paused: true,
            is_loaded: false,
            current_raw_frame: 0.0,
            current_frame: 0.0,
        }
    }

    /// `isPaused`.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    /// `isLoaded`.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.is_loaded
    }

    /// `currentFrame`: the frame within the loop, fractional.
    #[must_use]
    pub fn current_frame(&self) -> f64 {
        self.current_frame
    }

    /// `currentRawFrame`.
    #[must_use]
    pub fn current_raw_frame(&self) -> f64 {
        self.current_raw_frame
    }

    /// `totalFrames`.
    #[must_use]
    pub fn total_frames(&self) -> f64 {
        self.total_frames
    }

    /// `firstFrame`.
    #[must_use]
    pub fn first_frame(&self) -> f64 {
        self.first_frame
    }

    /// `checkLoaded`: the animation is ready. It draws the first frame, as `gotoFrame()` does.
    pub fn loaded(&mut self) -> Tick {
        self.is_loaded = true;
        self.goto_frame()
    }

    /// `play()`.
    pub fn play(&mut self, manager: &mut Manager) {
        if self.is_paused {
            self.is_paused = false;
            manager.add_playing();
        }
    }

    /// `pause()`.
    pub fn pause(&mut self, manager: &mut Manager) {
        if !self.is_paused {
            self.is_paused = true;
            manager.subtract_playing();
        }
    }

    /// `destroy()`: the animation leaves the manager. A request that is already out stays.
    pub fn destroy(&mut self, manager: &mut Manager) {
        if !self.is_paused {
            manager.subtract_playing();
        }
        self.is_paused = true;
    }

    /// `goToAndStop(value, isFrame)`: set the frame, draw it and pause.
    pub fn go_to_and_stop(&mut self, manager: &mut Manager, value: f64, is_frame: bool) -> Tick {
        let raw = if is_frame {
            value
        } else {
            value * self.frame_modifier
        };
        let tick = self.set_current_raw_frame(raw);
        self.pause(manager);
        tick
    }

    /// `advanceTime(dt)` with `dt` in milliseconds.
    pub fn advance_time(&mut self, manager: &mut Manager, delta: f64) -> Tick {
        if self.is_paused || !self.is_loaded {
            return Tick::default();
        }
        let mut next = self.current_raw_frame + delta * self.frame_modifier;
        let mut tick = Tick::default();
        let mut complete = false;
        if next >= self.total_frames - 1.0 && self.frame_modifier > 0.0 {
            if !self.looping {
                complete = true;
                next = self.total_frames - 1.0;
            } else if next >= self.total_frames {
                self.play_count += 1;
                tick = self.set_current_raw_frame(next % self.total_frames);
                self.completed_loop = true;
            } else {
                tick = self.set_current_raw_frame(next);
            }
        } else if next < 0.0 {
            // Only reached with a negative frame, which `go_to_and_stop` can set.
            if !self.looping {
                complete = true;
                next = 0.0;
            } else {
                self.play_count -= 1;
                tick = self.set_current_raw_frame(self.total_frames + next % self.total_frames);
                self.completed_loop = true;
            }
        } else {
            tick = self.set_current_raw_frame(next);
        }
        if complete {
            tick = self.set_current_raw_frame(next);
            self.pause(manager);
        }
        tick
    }

    /// `setCurrentRawFrameValue`.
    fn set_current_raw_frame(&mut self, value: f64) -> Tick {
        self.current_raw_frame = value;
        self.goto_frame()
    }

    /// `gotoFrame`, with sub-frames on: the frame is not rounded down.
    fn goto_frame(&mut self) -> Tick {
        self.current_frame = self.current_raw_frame;
        if !self.is_loaded {
            return Tick::default();
        }
        Tick {
            render: Some(self.current_frame + self.first_frame),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A manager and the clock of one animation, to drive them as a page would.
    struct Rig {
        manager: Manager,
        clock: Clock,
    }

    impl Rig {
        /// A 24 fps animation of 48 frames, loaded and not playing.
        fn new(looping: bool) -> Self {
            let mut clock = Clock::new(24.0, 0.0, 48.0, looping);
            let _ = clock.loaded();
            Self {
                manager: Manager::new(),
                clock,
            }
        }

        fn playing() -> Self {
            let mut rig = Self::new(true);
            rig.clock.play(&mut rig.manager);
            rig
        }

        /// One frame request fires at `time`. The result is the frame that was drawn, if any.
        fn frame(&mut self, time: f64) -> Option<f64> {
            assert!(self.manager.wants_frame(), "no frame requested at {time}");
            let mut drawn = None;
            let clock = &mut self.clock;
            self.manager.on_frame(time, |manager, delta| {
                drawn = clock.advance_time(manager, delta).render;
            });
            drawn
        }

        fn run(&mut self, times: &[f64]) -> Vec<Option<f64>> {
            times.iter().map(|&time| self.frame(time)).collect()
        }

        fn pause(&mut self) {
            self.clock.pause(&mut self.manager);
        }

        fn play(&mut self) {
            self.clock.play(&mut self.manager);
        }
    }

    /// Whether a drawn frame is the expected one, up to rounding of the product `ms * 0.024`.
    fn is_frame(drawn: Option<f64>, expected: f64) -> bool {
        drawn.is_some_and(|frame| (frame - expected).abs() < 1e-9)
    }

    #[test]
    fn load_draws_the_first_frame() {
        let mut clock = Clock::new(24.0, 3.0, 51.0, true);
        assert_eq!(clock.loaded().render, Some(3.0));
        assert!(clock.is_paused());
        assert!(!Manager::new().wants_frame());
    }

    #[test]
    fn the_first_frame_after_play_only_sets_the_origin() {
        let mut rig = Rig::playing();
        assert!(rig.manager.wants_frame());
        let frames = rig.run(&[1000.0, 1000.0 + 1000.0 / 24.0]);
        assert_eq!(frames[0], None);
        assert!(is_frame(frames[1], 1.0));
    }

    #[test]
    fn time_maps_to_frames_at_the_frame_rate() {
        let mut rig = Rig::playing();
        let _ = rig.run(&[0.0]);
        let frames = rig.run(&[500.0]);
        assert!(is_frame(frames[0], 12.0));
    }

    #[test]
    fn a_loop_wraps_with_the_remainder() {
        let mut rig = Rig::playing();
        let _ = rig.run(&[0.0]);
        // 2.5 s is 60 frames: one loop of 48 and 12 more.
        let frames = rig.run(&[2500.0]);
        assert!(is_frame(frames[0], 12.0));
    }

    #[test]
    fn a_frame_just_below_the_end_stays_in_the_loop() {
        let mut rig = Rig::playing();
        let _ = rig.run(&[0.0]);
        let frames = rig.run(&[1999.0]);
        let frame = frames[0].unwrap_or(f64::NAN);
        assert!(frame > 47.9 && frame < 48.0, "{frame}");
    }

    #[test]
    fn without_a_loop_the_animation_stops_on_the_last_frame() {
        let mut rig = Rig::new(false);
        rig.play();
        let _ = rig.run(&[0.0]);
        let frames = rig.run(&[5000.0]);
        assert_eq!(frames, vec![Some(47.0)]);
        assert!(rig.clock.is_paused());
        assert!(
            !rig.manager.wants_frame(),
            "the manager stops asking when nothing plays"
        );
    }

    #[test]
    fn pause_stops_the_requests_at_the_next_frame() {
        let mut rig = Rig::playing();
        let _ = rig.run(&[0.0, 100.0]);
        rig.pause();
        assert!(rig.manager.wants_frame());
        assert_eq!(rig.frame(116.0), None);
        assert!(!rig.manager.wants_frame());
        assert!((rig.clock.current_raw_frame() - 2.4).abs() < 1e-9);
    }

    #[test]
    fn play_after_a_stop_starts_again_from_a_new_origin() {
        let mut rig = Rig::playing();
        let _ = rig.run(&[0.0, 100.0]);
        rig.pause();
        let _ = rig.frame(116.0);
        // A long pause. The first frame after play() must not count it.
        rig.play();
        assert!(rig.manager.wants_frame());
        let frames = rig.run(&[60_000.0, 60_100.0]);
        assert_eq!(frames[0], None);
        assert!(is_frame(frames[1], 4.8), "{:?}", frames[1]);
    }

    #[test]
    fn play_before_the_pending_frame_keeps_the_old_origin() {
        let mut rig = Rig::playing();
        let _ = rig.run(&[0.0, 100.0]);
        rig.pause();
        rig.play();
        // The request that was out serves the new play. It counts the time since its last frame.
        let frames = rig.run(&[200.0]);
        assert_eq!(frames.len(), 1);
        assert!(is_frame(frames[0], 4.8), "{:?}", frames[0]);
    }

    #[test]
    fn go_to_and_stop_draws_and_pauses() {
        let mut rig = Rig::playing();
        let tick = rig.clock.go_to_and_stop(&mut rig.manager, 7.25, true);
        assert_eq!(tick.render, Some(7.25));
        assert!(rig.clock.is_paused());
        assert_eq!(rig.clock.current_frame(), 7.25);
    }

    #[test]
    fn go_to_and_stop_in_time_scales_by_the_frame_modifier() {
        let mut rig = Rig::playing();
        let tick = rig.clock.go_to_and_stop(&mut rig.manager, 500.0, false);
        assert!(is_frame(tick.render, 12.0));
    }

    #[test]
    fn a_paused_clock_does_not_advance() {
        let mut rig = Rig::new(true);
        let tick = rig.clock.advance_time(&mut rig.manager, 1000.0);
        assert_eq!(tick, Tick::default());
        assert_eq!(rig.clock.current_raw_frame(), 0.0);
    }

    #[test]
    fn an_unloaded_clock_does_not_advance_or_draw() {
        let mut manager = Manager::new();
        let mut clock = Clock::new(24.0, 0.0, 48.0, true);
        clock.play(&mut manager);
        assert_eq!(clock.advance_time(&mut manager, 1000.0), Tick::default());
        assert_eq!(
            clock.go_to_and_stop(&mut manager, 5.0, true),
            Tick::default()
        );
    }

    #[test]
    fn destroy_leaves_the_manager_and_keeps_the_pending_request() {
        let mut rig = Rig::playing();
        rig.clock.destroy(&mut rig.manager);
        assert!(rig.clock.is_paused());
        assert_eq!(rig.manager.playing(), 0);
        assert!(rig.manager.wants_frame());
        let _ = rig.frame(0.0);
        assert_eq!(rig.frame(16.0), None);
        assert!(!rig.manager.wants_frame());
    }

    #[test]
    fn a_new_animation_takes_over_the_request_of_a_destroyed_one() {
        let mut rig = Rig::playing();
        let _ = rig.run(&[0.0, 100.0]);
        rig.clock.destroy(&mut rig.manager);
        let mut next = Clock::new(24.0, 0.0, 48.0, true);
        let _ = next.loaded();
        next.play(&mut rig.manager);
        assert!(rig.manager.wants_frame());
        let mut drawn = None;
        rig.manager.on_frame(200.0, |manager, delta| {
            drawn = next.advance_time(manager, delta).render;
        });
        assert!(is_frame(drawn, 2.4), "{drawn:?}");
    }

    #[test]
    fn the_first_frame_number_adds_to_the_drawn_frame() {
        let mut clock = Clock::new(24.0, 10.0, 58.0, true);
        let _ = clock.loaded();
        let mut manager = Manager::new();
        clock.play(&mut manager);
        let mut drawn = None;
        manager.on_frame(0.0, |_, _| {});
        manager.on_frame(500.0, |manager, delta| {
            drawn = clock.advance_time(manager, delta).render;
        });
        assert!(is_frame(drawn, 22.0), "{drawn:?}");
    }
}
