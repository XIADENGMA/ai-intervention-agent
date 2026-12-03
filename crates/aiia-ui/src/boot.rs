//! Start and stop the page.
//!
//! The module script runs after the document is parsed. [`start`] binds the elements of the
//! shell, makes the context and runs the `init` functions of [`crate::registry`] in their order.
//! When a required id is missing, it shows an error screen that lists every missing id and does
//! nothing else, so a broken template is a visible failure and not a page that half works.
//!
//! [`teardown`] undoes all of it: it drops every listener, timer and service that the context
//! kept and frees the signals. The browser test counts listeners before and after it.

use std::cell::RefCell;

use aiia_ui_core::lang::Lang;
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::dom;
use aiia_ui_web::els::{BindError, Els};
use aiia_ui_web::events::Listener;
use leptos::prelude::*;
use leptos::reactive::owner::Owner;
use wasm_bindgen::JsValue;
use web_sys::console;

use crate::app_ctx::{AppCtx, Env};
use crate::seams::Seams;

/// One step of the start-up: a name for the log and a function of the context.
///
/// A slice is a `fn(&AppCtx)` in the list of [`crate::registry::INITS`]. The registry knows
/// nothing else about the slices.
#[derive(Clone, Copy)]
pub struct Init {
    pub name: &'static str,
    pub run: fn(&AppCtx),
}

/// Run the `init` functions in order, each with the same context, and give their names in the
/// order that they ran.
pub fn run_inits(ctx: &AppCtx, inits: &[Init]) -> Vec<&'static str> {
    inits
        .iter()
        .map(|init| {
            (init.run)(ctx);
            init.name
        })
        .collect()
}

struct Running {
    owner: Owner,
    ctx: AppCtx,
}

thread_local! {
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
    /// The listener that waits for `DOMContentLoaded`, when the script runs earlier.
    static WAITING: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

/// Start the page when the document is ready.
pub fn start(inits: &'static [Init]) {
    std::panic::set_hook(Box::new(|info| {
        console::error_1(&JsValue::from_str(&format!(
            "[aiia] the page code panicked: {info}"
        )));
    }));
    let Ok(document) = dom::document() else {
        console::error_1(&JsValue::from_str("[aiia] the page has no document"));
        return;
    };
    if document.ready_state() != "loading" {
        boot(inits);
        return;
    }
    // A module script is deferred, so the document is parsed when it runs. This branch is for a
    // loader that runs earlier. The listener stays until teardown: a guard must not be dropped
    // from inside its own callback.
    match Listener::add::<web_sys::Event>(&document, "DOMContentLoaded", move |_| boot(inits)) {
        Ok(listener) => WAITING.with(|waiting| *waiting.borrow_mut() = Some(listener)),
        Err(error) => console::error_1(&JsValue::from_str(&format!("[aiia] cannot wait: {error}"))),
    }
}

fn boot(inits: &'static [Init]) {
    if RUNNING.with(|running| running.borrow().is_some()) {
        return;
    }
    let els = match Els::bind() {
        Ok(els) => els,
        Err(error) => {
            show_error_screen(&error);
            return;
        }
    };
    let owner = Owner::new();
    let ctx = owner.with(|| {
        // The language is shared with the HTTP service, which names it in `Accept-Language`.
        let lang = RwSignal::new(Lang::DEFAULT);
        let env = Env::web(els, move || lang.get_untracked().code().to_owned());
        let ctx = AppCtx::with_lang(env, Seams::doubles(), lang);
        ctx.provide();
        let ran = run_inits(&ctx, inits);
        console::debug_1(&JsValue::from_str(&format!(
            "[aiia] started: {}",
            ran.join(", ")
        )));
        ctx
    });
    RUNNING.with(|running| *running.borrow_mut() = Some(Running { owner, ctx }));
}

/// Undo the start: drop the listeners, timers and services, and free the state. Calling it on a
/// page that is not running does nothing.
pub fn teardown() {
    WAITING.with(|waiting| waiting.borrow_mut().take());
    let running = RUNNING.with(|running| running.borrow_mut().take());
    if let Some(running) = running {
        let kept = running.ctx.dispose();
        running.owner.cleanup();
        console::debug_1(&JsValue::from_str(&format!(
            "[aiia] torn down: {kept} guards dropped"
        )));
    }
}

/// Show a message through the status line of the page that is running. The browser test uses
/// it. The page itself calls the `Status` seam.
pub fn show_status(message: &str, kind: &str) -> bool {
    let Some(kind) = StatusKind::parse(kind) else {
        return false;
    };
    let ctx = RUNNING.with(|running| running.borrow().as_ref().map(|running| running.ctx));
    match ctx {
        Some(ctx) => {
            ctx.seams().status.status(message, kind);
            true
        }
        None => false,
    }
}

/// The context of the page that is running. The exports that the browser test calls use it, so
/// that each slice can offer its own without a new line in this file.
pub(crate) fn running_ctx() -> Option<AppCtx> {
    RUNNING.with(|running| running.borrow().as_ref().map(|running| running.ctx))
}

/// The id of the error screen.
pub const ERROR_SCREEN_ID: &str = "aiia-boot-error";

/// The text of the error screen: one line to say what happened, then one line for each problem
/// that `Els::bind` found. The text is English because no translation exists yet at this point.
pub fn error_screen_text(error: &BindError) -> String {
    let mut text =
        String::from("The page could not start, because its HTML does not match the code.");
    for line in error.lines() {
        text.push('\n');
        text.push_str(&line);
    }
    text
}

fn show_error_screen(error: &BindError) {
    let text = error_screen_text(error);
    console::error_1(&JsValue::from_str(&format!("[aiia] {text}")));
    let (Ok(screen), Some(body)) = (dom::create_html("div"), dom::body()) else {
        return;
    };
    screen.set_id(ERROR_SCREEN_ID);
    dom::set_attr(&screen, "role", "alert");
    for (property, value) in [
        ("position", "fixed"),
        ("inset", "0"),
        ("z-index", "2147483647"),
        ("padding", "2rem"),
        ("background", "#fff"),
        ("color", "#b00020"),
        ("font", "16px/1.5 system-ui, sans-serif"),
        ("white-space", "pre-wrap"),
        ("overflow", "auto"),
    ] {
        dom::set_style(&screen, property, value);
    }
    dom::set_text(&screen, &text);
    if let Err(error) = body.append_child(&screen) {
        console::error_2(
            &JsValue::from_str("[aiia] the error screen was not added"),
            &error,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use aiia_ui_web::els::WrongType;

    use super::*;

    thread_local! {
        static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn note(name: &str, ctx: &AppCtx) {
        // Each init sees the same context: the first one leaves a mark that the next one reads.
        let marks = ctx.new_task_hint.get_untracked().count;
        ctx.new_task_hint.update(|hint| hint.count += 1);
        LOG.with(|log| log.borrow_mut().push(format!("{name}:{marks}")));
    }

    fn first(ctx: &AppCtx) {
        note("first", ctx);
    }

    fn second(ctx: &AppCtx) {
        note("second", ctx);
    }

    #[test]
    fn inits_run_in_the_order_of_the_list_with_one_shared_context() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _) = AppCtx::for_tests();
            LOG.with(|log| log.borrow_mut().clear());
            let ran = run_inits(
                &ctx,
                &[
                    Init {
                        name: "one",
                        run: first,
                    },
                    Init {
                        name: "two",
                        run: second,
                    },
                ],
            );
            assert_eq!(ran, ["one", "two"]);
            assert_eq!(
                LOG.with(|log| log.borrow().clone()),
                ["first:0", "second:1"]
            );
        });
        owner.cleanup();
    }

    #[test]
    fn an_empty_list_runs_nothing() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _) = AppCtx::for_tests();
            assert!(run_inits(&ctx, &[]).is_empty());
        });
        owner.cleanup();
    }

    #[test]
    fn the_error_screen_names_every_missing_id_and_every_wrong_element() {
        let error = BindError {
            no_document: false,
            missing: vec!["submit-btn", "feedback-text"],
            wrong_type: vec![WrongType {
                id: "language-select",
                expected: "HtmlSelectElement",
                found: "div".into(),
            }],
        };
        let text = error_screen_text(&error);
        assert!(text.starts_with("The page could not start"));
        assert!(text.contains("2 required ids are missing: submit-btn, feedback-text"));
        assert!(text.contains("`language-select` should be HtmlSelectElement and is <div>"));
        assert_eq!(text.lines().count(), 3);
    }

    #[test]
    fn show_status_before_the_page_runs_is_refused_and_so_is_an_unknown_kind() {
        assert!(!show_status("hello", "success"));
        assert!(!show_status("hello", "loud"));
    }

    #[test]
    fn teardown_with_nothing_running_does_nothing() {
        teardown();
        teardown();
    }
}
