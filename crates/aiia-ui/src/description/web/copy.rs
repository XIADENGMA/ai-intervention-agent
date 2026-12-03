//! The copy button of a code block: `DOMSecurity.createCopyButton` (`dom-security.js:184`).
//!
//! The Markdown pass leaves an empty `code-toolbar` after each `<pre>`. This puts a button into
//! it. A click copies the text of the block, shows `Copied` or `Copy failed` for two seconds, and
//! goes back to the label.

use std::cell::RefCell;
use std::rc::Rc;

use aiia_ui_web::clipboard;
use aiia_ui_web::dom::{self, TrustedHtml};
use aiia_ui_web::events::Listener;
use aiia_ui_web::timers::TimerToken;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event};

use super::icons;
use crate::app_ctx::AppCtx;

/// How long the result stays on the button.
const RESTORE_MS: u32 = 2000;

const LABEL_KEY: &str = "page.copyCode";

fn escape_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn translate(ctx: &AppCtx, key: &str) -> String {
    ctx.seams().translate.t(key, None)
}

/// `idleHtml()`: the icon and the label. A label that is not translated yet is left empty, and the
/// next translation pass fills it through `data-i18n`.
fn idle_html(ctx: &AppCtx) -> String {
    let label = translate(ctx, LABEL_KEY);
    let text = if label == LABEL_KEY {
        String::new()
    } else {
        escape_text(&label)
    };
    format!(
        "{}<span data-i18n=\"{LABEL_KEY}\">{text}</span>",
        icons::COPY
    )
}

/// `showFeedback(html, stateClass)`.
fn show_feedback(
    ctx: AppCtx,
    button: &Element,
    restore: &Rc<RefCell<Option<TimerToken>>>,
    html: &str,
    state: &str,
) {
    // `clearTimeout(restoreTimer)`.
    restore.borrow_mut().take();
    dom::set_html(button, &TrustedHtml::new(html));
    dom::remove_class(button, "copied");
    dom::remove_class(button, "error");
    dom::add_class(button, state);
    let target = button.clone();
    let token = ctx.scheduler().after(
        RESTORE_MS,
        Box::new(move || {
            dom::set_html(&target, &TrustedHtml::new(idle_html(&ctx)));
            dom::remove_class(&target, "copied");
            dom::remove_class(&target, "error");
        }),
    );
    *restore.borrow_mut() = Some(token);
}

/// One button with the listener and the timer that belong to it.
struct Button {
    element: Element,
    _click: Listener,
    _restore: Rc<RefCell<Option<TimerToken>>>,
}

/// The buttons that the page has made. A repaint drops the markup of the old ones, and the next
/// call drops the guards that belonged to them.
#[derive(Default)]
pub struct CopyButtons {
    buttons: RefCell<Vec<Button>>,
}

impl CopyButtons {
    /// The code blocks of `container` get a button each, unless they have one already.
    pub fn add_to(&self, ctx: AppCtx, container: &Element) {
        self.buttons
            .borrow_mut()
            .retain(|button| button.element.is_connected());
        for toolbar in dom::query_all_in(container, ".code-toolbar") {
            if dom::query_in::<Element>(&toolbar, ".copy-button").is_some() {
                continue;
            }
            match make_button(ctx, &toolbar) {
                Some(button) => self.buttons.borrow_mut().push(button),
                None => continue,
            }
        }
    }

    /// How many buttons the page holds. The browser test reads it.
    pub fn len(&self) -> usize {
        self.buttons.borrow().len()
    }
}

/// The text of the block that a toolbar belongs to: `pre.textContent`.
fn block_text(toolbar: &Element) -> String {
    let sibling = toolbar
        .previous_element_sibling()
        .filter(|sibling| sibling.tag_name().eq_ignore_ascii_case("pre"));
    let block = sibling.or_else(|| {
        toolbar
            .parent_element()
            .and_then(|parent| dom::query_in::<Element>(&parent, "pre"))
    });
    block
        .and_then(|block| block.text_content())
        .unwrap_or_default()
}

fn make_button(ctx: AppCtx, toolbar: &Element) -> Option<Button> {
    let text = block_text(toolbar);
    let element = dom::create("button").ok()?;
    element.set_class_name("copy-button");
    dom::set_html(&element, &TrustedHtml::new(idle_html(&ctx)));
    dom::set_attr(&element, "aria-label", &translate(&ctx, LABEL_KEY));
    dom::set_attr(&element, "data-i18n-aria-label", LABEL_KEY);

    let restore: Rc<RefCell<Option<TimerToken>>> = Rc::default();
    let slot = Rc::clone(&restore);
    let click = Listener::add::<Event>(&element, "click", move |event| {
        let Some(button) = event
            .current_target()
            .and_then(|target| target.dyn_into::<Element>().ok())
        else {
            return;
        };
        // The write starts here, inside the click, because Safari refuses one that starts later.
        let pending = clipboard::begin_write(&text);
        let slot = Rc::clone(&slot);
        ctx.spawner().spawn(Box::pin(async move {
            let (icon, key, state) = if pending.finish().await {
                (icons::CHECK, "page.copied", "copied")
            } else {
                (icons::ERROR, "page.copyFailed", "error")
            };
            let html = format!("{icon}{}", escape_text(&translate(&ctx, key)));
            show_feedback(ctx, &button, &slot, &html, state);
        }));
    })
    .ok()?;

    toolbar.append_child(&element).ok()?;
    Some(Button {
        element,
        _click: click,
        _restore: restore,
    })
}
