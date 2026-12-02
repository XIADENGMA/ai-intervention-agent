//! Replays `contract/vectors/ui_lottie_player.json`, recorded by `tools/golden/js/lottie_player.mjs`
//! from the page's own `app.js` running on `lottie.min.js`.
//!
//! Each case is a list of events that reach the page. A fake host plays the browser around the
//! Rust player. After every event the player must be in the state that the page was in: the same
//! animations made, the same pause, the same frame, the same canvas calls, the same container, the
//! same timers and frame request.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use aiia_contract::Layout;
use aiia_contract::vectors::{self, Replay};
use aiia_ui_lottie::{FALLBACK_SVG, Host, Palette, Player, RecordingCanvas, Timer};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

mod common;

use common::digest;

fn lottie_dir() -> Result<std::path::PathBuf> {
    Ok(Layout::discover()?
        .root
        .join("src/ai_intervention_agent/static/lottie"))
}

/// What a host looked like when the player that owned it was dropped.
#[derive(Clone, Debug)]
struct Left {
    frame_request: bool,
    timers: Vec<(Timer, u32)>,
    observers: Vec<bool>,
    has_canvas: bool,
}

/// The page around the player, as the recorder's fake browser makes it.
struct FakeHost {
    left: Option<Rc<RefCell<Option<Left>>>>,
    hidden: bool,
    palette: Palette,
    size: (f64, f64),
    attached: bool,
    dpr: f64,
    observer_available: bool,
    canvases_made: usize,
    has_canvas: bool,
    fallback: bool,
    ambient: bool,
    fetches: usize,
    observers: Vec<bool>,
    timers: Vec<(Timer, u32)>,
    frame_request: bool,
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        if let Some(slot) = &self.left {
            *slot.borrow_mut() = Some(Left {
                frame_request: self.frame_request,
                timers: self.timers.clone(),
                observers: self.observers.clone(),
                has_canvas: self.has_canvas,
            });
        }
    }
}

impl FakeHost {
    fn new(case: &Value) -> Result<Self> {
        let size = &case["size"];
        Ok(Self {
            left: None,
            hidden: false,
            palette: match case["theme"].as_str() {
                Some("light") => Palette::Light,
                _ => Palette::Dark,
            },
            size: (
                size[0].as_f64().context("size")?,
                size[1].as_f64().context("size")?,
            ),
            attached: true,
            dpr: case["dpr"].as_f64().unwrap_or(1.0),
            observer_available: case["observer"].as_bool().unwrap_or(true),
            canvases_made: 0,
            has_canvas: false,
            fallback: false,
            ambient: false,
            fetches: 0,
            observers: Vec::new(),
            timers: Vec::new(),
            frame_request: false,
        })
    }
}

impl Host for FakeHost {
    type Canvas = RecordingCanvas;

    fn page_hidden(&self) -> bool {
        self.hidden
    }

    fn palette(&self) -> Palette {
        self.palette
    }

    fn container(&self) -> Option<(f64, f64)> {
        self.attached.then_some(self.size)
    }

    fn device_pixel_ratio(&self) -> f64 {
        self.dpr
    }

    fn new_canvas(&mut self) -> Option<RecordingCanvas> {
        self.canvases_made += 1;
        self.has_canvas = true;
        self.fallback = false;
        Some(RecordingCanvas::new())
    }

    fn clear_container(&mut self) {
        self.has_canvas = false;
        self.fallback = false;
    }

    fn show_fallback(&mut self, svg: &str) {
        assert_eq!(svg, FALLBACK_SVG);
        self.has_canvas = false;
        self.fallback = true;
    }

    fn set_ambient_paused(&mut self, paused: bool) {
        self.ambient = paused;
    }

    fn request_data(&mut self) {
        self.fetches += 1;
    }

    fn observe_container(&mut self) -> bool {
        if !self.observer_available {
            return false;
        }
        // A new observer does not end the old ones. The player has to do that.
        self.observers.push(false);
        true
    }

    fn unobserve_container(&mut self) {
        self.observers.iter_mut().for_each(|gone| *gone = true);
    }

    fn start_timer(&mut self, timer: Timer, delay_ms: u32) {
        self.timers.push((timer, delay_ms));
    }

    fn clear_timer(&mut self, timer: Timer) {
        self.timers.retain(|(pending, _)| *pending != timer);
    }

    fn request_frame(&mut self) {
        self.frame_request = true;
    }

    fn cancel_frame(&mut self) {
        self.frame_request = false;
    }
}

type Page = Player<FakeHost>;

/// What the fake browser does when the host's frame request is served.
fn serve_frames(page: &mut Page, times: &[Value]) {
    for time in times {
        let hidden = page.host().hidden;
        if !hidden && page.host().frame_request {
            // The request is consumed. The player asks again if it wants to.
            page.host_mut().frame_request = false;
            page.on_frame(time.as_f64().unwrap_or(f64::NAN));
        }
    }
}

/// Timers of zero delay run before the next event, as in a browser.
fn settle(page: &mut Page) {
    while let Some(index) = page.host().timers.iter().position(|(_, delay)| *delay == 0) {
        let (timer, _) = page.host_mut().timers.remove(index);
        page.on_timer(timer);
    }
}

/// The wait that the page has for a theme change, in milliseconds. The recorder looks for a
/// timer of exactly this delay.
const THEME_WAIT_MS: u32 = 50;

fn theme_timer_pending(page: &Page) -> bool {
    page.host()
        .timers
        .contains(&(Timer::ThemeRebuild, THEME_WAIT_MS))
}

fn perform(page: &mut Page, step: &Value, text: &str) -> Result<()> {
    let name = step["op"].as_str().context("op")?;
    match name {
        "init" => page.init(),
        "data" => match step["fail"].as_str() {
            None => page.data_loaded(Some(text)),
            Some("reject" | "http500") => page.data_loaded(None),
            Some("badjson") => page.data_loaded(Some("{not json")),
            Some(other) => bail!("unknown failure {other}"),
        },
        "hidden" => {
            page.host_mut().hidden = step["value"].as_bool().context("value")?;
            page.on_visibility_change();
        }
        "set_hidden" => page.host_mut().hidden = step["value"].as_bool().context("value")?,
        "blur" => page.on_blur(),
        "focus" => page.on_focus(),
        "pointerdown" | "keydown" => page.on_interaction(),
        "pagehide" => page.on_pagehide(),
        "pageshow" => page.on_pageshow(step["persisted"].as_bool().context("persisted")?),
        "theme" => {
            page.host_mut().palette = match step["value"].as_str() {
                Some("light") => Palette::Light,
                _ => Palette::Dark,
            };
            page.on_theme_changed();
        }
        "theme_timer" => {
            if !theme_timer_pending(page) {
                bail!("no theme timer is waiting");
            }
            page.host_mut()
                .timers
                .retain(|(timer, _)| *timer != Timer::ThemeRebuild);
            page.on_timer(Timer::ThemeRebuild);
        }
        "size" => {
            page.host_mut().size = (
                step["w"].as_f64().context("w")?,
                step["h"].as_f64().context("h")?,
            );
        }
        "observe" => {
            if page.host().observers.iter().any(|gone| !gone) {
                page.on_container_resized();
            }
        }
        "sync" => page.sync_playback(),
        "frames" => serve_frames(page, step["times"].as_array().context("times")?),
        "retire" => page.retire(),
        "reactivate" => page.reactivate(),
        "remove_container" => page.host_mut().attached = false,
        "add_container" => page.host_mut().attached = true,
        other => bail!("unknown op {other}"),
    }
    settle(page);
    Ok(())
}

/// What the recorder writes down after a step.
fn observe(page: &mut Page) -> Value {
    let (paused, frame) = match page.item() {
        Some(item) => (
            json!(item.is_paused()),
            aiia_ui_lottie::canvas::json_number(item.current_frame()),
        ),
        None => (Value::Null, Value::Null),
    };
    let calls: Vec<Value> = page
        .item_mut()
        .map(|item| {
            item.canvas_mut()
                .take()
                .iter()
                .map(aiia_ui_lottie::Call::to_json)
                .collect()
        })
        .unwrap_or_default();
    let host = page.host();
    json!({
        "made": host.canvases_made,
        "paused": paused,
        "frame": frame,
        "calls": [calls.len(), digest(&calls)],
        "canvases": usize::from(host.has_canvas),
        "html": if host.fallback { "svg" } else { "" },
        "ambient": host.ambient,
        "observers": [host.observers.len(), host.observers.iter().filter(|gone| !**gone).count()],
        "theme_timer": theme_timer_pending(page),
        "frame_request": host.frame_request,
        "fetches": host.fetches,
    })
}

#[test]
fn the_player_follows_the_page_event_by_event() -> Result<()> {
    let data = vectors::load("ui_lottie_player")?;
    let lottie_dir = lottie_dir()?;
    let mut replay = Replay::new();
    for case in data["cases"].as_array().context("cases")? {
        let name = case["name"].as_str().unwrap_or("?");
        let file = case["file"].as_str().context("file")?;
        let text = fs::read_to_string(lottie_dir.join(file)).with_context(|| file.to_owned())?;
        let mut page = Player::new(FakeHost::new(case)?);
        let steps = case["steps"].as_array().context("steps")?;
        let out = case["out"].as_array().context("out")?;
        assert_eq!(steps.len(), out.len(), "{name}: one state per step");
        for (index, step) in steps.iter().enumerate() {
            perform(&mut page, step, &text).with_context(|| format!("{name}, step {index}"))?;
            let got = observe(&mut page);
            replay.check(&format!("{name}, step {index}"), step, &got, &out[index]);
        }
    }
    replay.finish("ui_lottie_player");
    Ok(())
}

#[test]
fn the_fallback_markup_is_the_one_of_the_page() -> Result<()> {
    let data = vectors::load("ui_lottie_player")?;
    assert_eq!(data["fallback_svg"].as_str(), Some(FALLBACK_SVG));
    Ok(())
}

#[test]
fn dropping_the_player_cancels_its_frame_request_and_timers() -> Result<()> {
    let data = vectors::load("ui_lottie_player")?;
    let case = &data["cases"][0];
    let file = case["file"].as_str().context("file")?;
    let text = fs::read_to_string(lottie_dir()?.join(file))?;
    let left: Rc<RefCell<Option<Left>>> = Rc::default();
    let mut host = FakeHost::new(case)?;
    host.left = Some(Rc::clone(&left));
    let mut page = Player::new(host);
    page.init();
    page.data_loaded(Some(&text));
    page.on_theme_changed();
    assert!(page.host().frame_request, "the animation plays");
    assert!(theme_timer_pending(&page));
    assert!(page.host().observers.iter().any(|gone| !gone));
    drop(page);
    let end = left.borrow().clone().context("the host was dropped")?;
    assert!(!end.frame_request, "the frame request is cancelled");
    assert!(end.timers.is_empty(), "the timers are cleared");
    assert!(end.observers.iter().all(|gone| *gone), "the watch is over");
    assert!(!end.has_canvas, "the container is empty");
    Ok(())
}
