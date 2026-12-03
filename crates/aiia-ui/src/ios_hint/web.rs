//! The browser side of the iOS hint: what the page knows of the device, and the banner in the DOM.

use std::rc::Rc;

use aiia_ui_web::dom::{self, TrustedHtml};
use aiia_ui_web::events::Listener;
use js_sys::Reflect;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlButtonElement, HtmlElement};

use super::{Banner, BannerView, Device, Texts};

/// The id of the banner, and of its close button and its title.
const BANNER_ID: &str = "ios-a2hs-hint-banner";
const DISMISS_ID: &str = "ios-a2hs-hint-dismiss";
const TITLE_ID: &str = "ios-a2hs-title";

/// The flag that the template of the page sets when the server knows of a dismissal.
const FLAG: &str = "AIIA_IOS_A2HS_DISMISSED";

/// The two icons, as the old script wrote them. They are fixed strings of the page. No text of a
/// person or a translation goes into them.
const ICON_SVG: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" "#,
    r#"viewBox="0 0 24 24" fill="none" stroke="currentColor" "#,
    r#"stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">"#,
    r#"<path d="M8 12h8M12 8v8M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z"/></svg>"#,
);
const DISMISS_SVG: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" "#,
    r#"viewBox="0 0 24 24" fill="none" stroke="currentColor" "#,
    r#"stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" "#,
    r#"aria-hidden="true">"#,
    r#"<line x1="18" y1="6" x2="6" y2="18"/>"#,
    r#"<line x1="6" y1="6" x2="18" y2="18"/></svg>"#,
);

/// The device that the page runs on.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebDevice;

fn navigator() -> Option<web_sys::Navigator> {
    Some(dom::window().ok()?.navigator())
}

fn window_value(name: &str) -> Option<JsValue> {
    let window = dom::window().ok()?;
    Reflect::get(&window, &JsValue::from_str(name)).ok()
}

impl Device for WebDevice {
    fn user_agent(&self) -> String {
        navigator()
            .and_then(|navigator| navigator.user_agent().ok())
            .unwrap_or_default()
    }

    fn platform(&self) -> String {
        navigator()
            .and_then(|navigator| navigator.platform().ok())
            .unwrap_or_default()
    }

    fn max_touch_points(&self) -> f64 {
        navigator().map_or(0.0, |navigator| f64::from(navigator.max_touch_points()))
    }

    fn navigator_standalone(&self) -> bool {
        navigator()
            .and_then(|navigator| Reflect::get(&navigator, &JsValue::from_str("standalone")).ok())
            .is_some_and(|standalone| standalone.as_bool() == Some(true))
    }

    fn display_standalone(&self) -> bool {
        let Ok(window) = dom::window() else {
            return false;
        };
        let Some(match_media) =
            window_value("matchMedia").and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        else {
            return false;
        };
        match_media
            .call1(&window, &JsValue::from_str("(display-mode: standalone)"))
            .ok()
            .and_then(|list| Reflect::get(&list, &JsValue::from_str("matches")).ok())
            .is_some_and(|matches| matches.is_truthy())
    }

    fn dismissed_flag(&self) -> bool {
        window_value(FLAG).is_some_and(|flag| flag.as_bool() == Some(true))
    }

    fn set_dismissed_flag(&self) {
        if let Ok(window) = dom::window() {
            // A page that refuses the write still hides the banner through `localStorage`.
            let _ = Reflect::set(&window, &JsValue::from_str(FLAG), &JsValue::TRUE);
        }
    }
}

/// The banner of the page.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebBannerView;

struct WebBanner {
    root: HtmlElement,
    /// Held so that the close button keeps its listener while the banner exists.
    _listener: Listener,
}

fn div(class: &str) -> Option<HtmlElement> {
    let element = dom::create_html("div").ok()?;
    element.set_class_name(class);
    Some(element)
}

fn with_text(class: &str, text: &str) -> Option<HtmlElement> {
    let element = div(class)?;
    dom::set_text(&element, text);
    Some(element)
}

impl BannerView for WebBannerView {
    fn exists(&self) -> bool {
        dom::by_id::<web_sys::Element>(BANNER_ID).is_some()
    }

    fn open(&self, texts: &Texts, on_dismiss: Rc<dyn Fn()>) -> Option<Rc<dyn Banner>> {
        let root = dom::create_html("div").ok()?;
        root.set_id(BANNER_ID);
        root.set_class_name("ios-a2hs-banner");
        dom::set_attr(&root, "role", "dialog");
        dom::set_attr(&root, "aria-modal", "false");
        dom::set_attr(&root, "aria-labelledby", TITLE_ID);

        let content = div("ios-a2hs-banner__content")?;
        let icon = div("ios-a2hs-banner__icon")?;
        dom::set_attr(&icon, "aria-hidden", "true");
        dom::set_html(&icon, &TrustedHtml::new(ICON_SVG));

        let text = div("ios-a2hs-banner__text")?;
        let title = dom::create_html("div").ok()?;
        title.set_id(TITLE_ID);
        title.set_class_name("ios-a2hs-banner__title");
        dom::set_text(&title, &texts.title);
        let description = with_text("ios-a2hs-banner__desc", &texts.description)?;
        text.append_child(&title).ok()?;
        text.append_child(&description).ok()?;
        content.append_child(&icon).ok()?;
        content.append_child(&text).ok()?;

        let dismiss: HtmlButtonElement = dom::create("button").ok()?.dyn_into().ok()?;
        dismiss.set_id(DISMISS_ID);
        dismiss.set_type("button");
        dismiss.set_class_name("ios-a2hs-banner__dismiss");
        dom::set_attr(&dismiss, "aria-label", &texts.dismiss_label);
        dom::set_attr(&dismiss, "title", &texts.dismiss_title);
        dom::set_html(&dismiss, &TrustedHtml::new(DISMISS_SVG));
        let listener = Listener::add(dismiss.as_ref(), "click", move |_: web_sys::Event| {
            on_dismiss()
        })
        .ok()?;

        root.append_child(&content).ok()?;
        root.append_child(&dismiss).ok()?;
        dom::body()?.append_child(&root).ok()?;
        Some(Rc::new(WebBanner {
            root,
            _listener: listener,
        }))
    }
}

impl Banner for WebBanner {
    fn show(&self) {
        dom::add_class(&self.root, "ios-a2hs-banner--visible");
    }

    fn remove(&self) {
        self.root.remove();
    }
}

impl Drop for WebBanner {
    fn drop(&mut self) {
        self.root.remove();
    }
}
