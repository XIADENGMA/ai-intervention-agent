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
mod fakes;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use crate::app_ctx::AppCtx;

use self::browser::WebBrowser;
use self::driver::Driver;
use self::page::WebPage;

/// Start the live updates on the page. Called from the registry.
pub fn init(ctx: &AppCtx) {
    let page = Rc::new(WebPage::new(ctx.els()));
    // The driver registers itself with the context, which keeps it until the page goes.
    Driver::start(*ctx, Rc::new(WebBrowser), page);
}
