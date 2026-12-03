//! The settings dialog. Slice S9. JS: `settings-manager.js`.
//!
//! * [`page`] is what the manager needs of the page: a trait over the elements of the dialog, and
//!   the table that says which DOM event becomes which [`page::Event`].
//! * [`fake`] is a page that runs on the host, for the tests of the manager.
//! * [`web`] is the page in the browser: the listeners, the elements, `inert` and the focus.
//! * [`manager`] is `SettingsManager`: loading, saving, the queues and epochs, and the opening
//!   and closing of the dialog.
//!
//! The rules that decide what a box means are in `aiia_ui_core::settings_rules`.

pub mod fake;
pub mod manager;
pub mod page;
#[cfg(test)]
mod tests;
pub mod web;

use std::rc::Rc;

use crate::app_ctx::AppCtx;
use crate::seams::{BoardHooks, LocalFuture, SettingsApplied};

/// What the live updates (S2) ask of the dialog: the future that ends when the settings are
/// applied, which the notice of the first task list waits for (`_afterNotificationSettings`).
struct AppliedHook(manager::Gate);

impl BoardHooks for AppliedHook {
    fn settings_applied(&self) -> Option<LocalFuture<()>> {
        Some(self.0.wait())
    }
}

/// The `init` of slice S9. It makes the manager over the page of the browser, tells the seams
/// that the settings are applied once the first reading is over (S8 starts the notification
/// manager after it, and S2 holds its first notice until it), hooks the language switch, and
/// starts what `app.js` starts at load: read the settings, hand them to the notification manager.
pub fn init(ctx: &AppCtx) {
    let page = web::WebPage::new();
    let manager = manager::Manager::new(*ctx, page.clone());
    let gate = manager.gate();
    ctx.seams().hooks.add(Rc::new(AppliedHook(gate.clone())));
    ctx.update_seams(|seams| seams.settings_applied = Rc::new(gate));
    let weak = Rc::downgrade(&manager);
    ctx.seams().lang_hooks.after_switch(Box::new(move |event| {
        if let Some(manager) = weak.upgrade() {
            manager.after_language_switch(event);
        }
    }));
    manager.boot();
    ctx.keep(manager);
    ctx.keep(page);
}
