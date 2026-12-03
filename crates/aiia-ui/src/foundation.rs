//! The `init` of slice S1: the status line and the translations.
//!
//! It makes the two services that every other slice calls, puts them where the seams are, binds
//! `#language-select`, and starts the translation of the page in the language that the server
//! chose or that the browser asks for.

use std::rc::Rc;

use aiia_ui_core::i18n::Translator;

use crate::app_ctx::AppCtx;
use crate::i18n::{I18n, PageGlobals, WebLangPage, bind_language_select};
use crate::status::StatusLine;
use crate::web_intl::WebIntl;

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
        Box::new(Translator::new(WebIntl)),
        globals.versions.clone(),
    );
    // The server writes the table of the language it rendered the page in. Registering it first
    // spares a request.
    if let (Some(lang), Some(table)) = (&globals.inline_lang, globals.inline_locale.clone()) {
        i18n.register_locale(lang, table);
    }
    install_i18n(ctx, &i18n);
    bind_language_select(ctx, &i18n);

    let options = globals.init_options();
    let starting = i18n.clone();
    ctx.spawner().spawn(Box::pin(async move {
        starting.init(options).await;
    }));
    ctx.keep(CloseOnDrop(i18n));
}

/// Put the translation runtime into the two seams that name it. A slot that stayed on its double
/// would take the calls of the other slices and show nothing, so a test checks this one.
fn install_i18n(ctx: &AppCtx, i18n: &I18n) {
    ctx.update_seams(|seams| {
        seams.translate = Rc::new(i18n.clone());
        seams.lang_hooks = Rc::new(i18n.clone());
    });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use aiia_ui_core::intl::NoIntl;
    use aiia_ui_core::lang::Lang;
    use leptos::reactive::owner::Owner;

    use super::*;
    use crate::i18n::doubles::FakeLangPage;
    use crate::i18n::{InitOptions, LOCALE_BASE_URL, SwitchEvent};

    #[test]
    fn the_seams_reach_the_runtime_that_the_page_uses() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let i18n = I18n::for_ctx(
                &ctx,
                Rc::new(FakeLangPage::default()),
                Box::new(Translator::new(NoIntl)),
                BTreeMap::new(),
            );
            install_i18n(&ctx, &i18n);
            handles
                .http
                .answer("/static/locales/en.json", 200, r#"{"hello":"Hello"}"#);
            handles
                .http
                .answer("/static/locales/zh-CN.json", 200, r#"{"hello":"你好"}"#);
            let seen = Rc::new(RefCell::new(Vec::<SwitchEvent>::new()));
            let sink = Rc::clone(&seen);
            ctx.seams()
                .lang_hooks
                .after_switch(Box::new(move |event| sink.borrow_mut().push(event.clone())));

            let starting = i18n.clone();
            ctx.spawner().spawn(Box::pin(async move {
                starting
                    .init(InitOptions {
                        lang: Some("en".into()),
                        locale_base_url: Some(LOCALE_BASE_URL.into()),
                        translate_dom: false,
                    })
                    .await;
            }));
            handles.settle();
            assert_eq!(ctx.seams().translate.t("hello", None), "Hello");

            i18n.switch_in_background("zh-CN".to_owned());
            handles.settle();
            assert_eq!(ctx.seams().translate.lang(), Lang::ZhCn);
            assert_eq!(ctx.seams().translate.t("hello", None), "你好");
            assert_eq!(
                *seen.borrow(),
                [SwitchEvent {
                    value: "zh-CN".into(),
                    lang: Lang::ZhCn
                }]
            );

            assert_eq!(Rc::strong_count(&seen), 2, "the hook holds the list");
            i18n.close();
            assert_eq!(Rc::strong_count(&seen), 1, "close lets go of the hooks");
            i18n.switch_in_background("en".to_owned());
            handles.settle();
            assert_eq!(seen.borrow().len(), 1, "a closed runtime runs no hook");
        });
        owner.cleanup();
    }
}
