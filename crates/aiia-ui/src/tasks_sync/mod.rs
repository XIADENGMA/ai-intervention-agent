//! Live updates (slice S2): the page keeps the task list current without the user doing anything.
//!
//! The decisions are in `aiia-ui-core`: `live` for when to read, `board` for what a read does,
//! and the small modules under them. This module is the driver that connects the two machines to
//! the browser and to [`crate::AppCtx`]. `api/ui-s2-live.md` maps each name of the old script to
//! its place here.
//!
//! - [`driver`]: carries out the effects of the machines and feeds back what happened.
//! - [`browser`]: the task stream, the channel between tabs, the page events and the reload.
//! - [`page`]: what the live updates write into the shell.
//! - [`net`]: the five requests of this slice.
//! - [`timers`]: named timers, and the graveyard for a guard that the browser still runs.
//! - [`pill`]: the words of the status pill.
//! - [`facts`]: small rules about the page that the board asks for.
//! - [`oneshot`]: a future that ends when its sender is dropped.

pub mod browser;
pub mod driver;
pub mod facts;
pub mod net;
pub mod oneshot;
pub mod page;
pub mod pill;
pub mod timers;

#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use aiia_ui_core::live;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::app_ctx::AppCtx;

use self::browser::WebBrowser;
use self::driver::Driver;
use self::page::WebPage;

thread_local! {
    static RUNNING: RefCell<Weak<Driver>> = const { RefCell::new(Weak::new()) };
}

/// Start the live updates on the page. Called from the registry.
pub fn init(ctx: &AppCtx) {
    let page = Rc::new(WebPage::new(ctx.els()));
    // The context keeps the driver until the page goes. The weak handle serves the test export.
    let driver = Driver::start(*ctx, Rc::new(WebBrowser), page);
    RUNNING.with(|running| *running.borrow_mut() = Rc::downgrade(&driver));
}

/// Say that this page has saved the config and expects the echo of it, so that the echo raises no
/// toast for `ms` milliseconds (5 s when `ms` is not a positive number). Gives `false` when the
/// page is not running. The old page offered this as `window.suppressLocalConfigChangedEcho`. The
/// settings dialog calls the `Live` seam, so the browser test uses this export in its place.
#[wasm_bindgen]
pub fn suppress_config_echo(ms: f64) -> bool {
    let driver = RUNNING.with(|running| running.borrow().upgrade());
    match driver {
        Some(driver) => {
            driver.feed_live(live::Input::SuppressConfigEcho { ms: Some(ms) });
            true
        }
        None => false,
    }
}
