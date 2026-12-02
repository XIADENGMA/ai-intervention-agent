//! The `init` of slice S1: the status line and the translations.
//!
//! It makes the two services that every other slice calls, puts them where the seams are, binds
//! `#language-select`, and starts the translation of the page in the language that the server
//! chose or that the browser asks for.

use std::rc::Rc;

use crate::app_ctx::AppCtx;
use crate::i18n::{FlatCatalog, I18n, PageGlobals, WebLangPage, bind_language_select};
use crate::status::StatusLine;

/// Closes the translation runtime when the page is torn down, so that a locale file that is
/// still on its way finds nothing to write to.
struct CloseOnDrop(I18n);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

pub fn init(ctx: &AppCtx) {
    let status = StatusLine::for_page(ctx);
    ctx.update_seams(|seams| seams.status = Rc::new(status.clone()));
    ctx.keep(status);

    let globals = PageGlobals::read();
    let i18n = I18n::for_ctx(
        ctx,
        Rc::new(WebLangPage),
        Box::new(FlatCatalog::new()),
        globals.versions.clone(),
    );
    // The server writes the table of the language it rendered the page in. Registering it first
    // spares a request.
    if let (Some(lang), Some(table)) = (&globals.inline_lang, globals.inline_locale.clone()) {
        i18n.register_locale(lang, table);
    }
    ctx.update_seams(|seams| seams.translate = Rc::new(i18n.clone()));
    bind_language_select(ctx, &i18n);

    let options = globals.init_options();
    let starting = i18n.clone();
    ctx.spawner().spawn(Box::pin(async move {
        starting.init(options).await;
    }));
    ctx.keep(CloseOnDrop(i18n));
}
