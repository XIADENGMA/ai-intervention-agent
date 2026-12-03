//! The settings dialog in the browser: the listeners, the elements by id, the `inert` marks and the
//! focus of the dialog, and the rows of the two lists.
//!
//! Each method is one place where the old script touched the DOM, in the same order and with the
//! same properties. The manager decides what to do. This file only does it, so it holds no
//! logic that a test on the host could miss. It is checked in a real browser, against the old
//! page.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::settings_rules::dialog::{Focusable, TAB_SELECTOR};
use aiia_ui_core::settings_rules::{Focus, PromptKind, RowAction};
use aiia_ui_web::WebError;
use aiia_ui_web::clipboard;
use aiia_ui_web::dom::{self, TrustedHtml};
use aiia_ui_web::events::Listener;
use js_sys::{Function, Reflect};
use wasm_bindgen::prelude::*;
use web_sys::{Element, Event, EventTarget, HtmlElement, HtmlInputElement, KeyboardEvent, console};

use super::page::{
    BINDINGS, BoxField, Event as DialogEvent, FieldTexts, Handler, KeyInfo, On, RowSync, RowTarget,
    RowValue, SettingsPage, Target, Where,
};
use crate::seams::{LocalFuture, PickedFile};

const PANEL: &str = "settings-panel";
const BUTTON: &str = "settings-btn";
const CONTAINER: &str = ".container";
/// What `showSettings` looks for to give the first focus.
const FIRST_CONTROL: &str =
    "button, [href], input, select, textarea, [tabindex]:not([tabindex=\"-1\"])";
const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// The four elements of the custom sound. The old script wires none of them unless all four are
/// in the page.
const SOUND_IDS: [&str; 4] = [
    "custom-sound-input",
    "custom-sound-test",
    "custom-sound-clear",
    "custom-sound-status",
];

/// The dialog's page in the browser.
pub struct WebPage {
    handler: RefCell<Option<Handler>>,
    listeners: RefCell<Vec<Listener>>,
    /// The `keydown` listener on the document. It is added the first time that the dialog opens
    /// and stays, because a guard must not drop from inside its own callback and the Escape key
    /// closes the dialog from there. `keys_on` says whether it should do anything.
    keys: RefCell<Option<Listener>>,
    keys_on: Rc<Cell<bool>>,
    open: Cell<bool>,
    previous_focus: RefCell<Option<Element>>,
    first_control: RefCell<Option<Element>>,
    ring: RefCell<Vec<Element>>,
}

impl WebPage {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            handler: RefCell::new(None),
            listeners: RefCell::new(Vec::new()),
            keys: RefCell::new(None),
            keys_on: Rc::new(Cell::new(false)),
            open: Cell::new(false),
            previous_focus: RefCell::new(None),
            first_control: RefCell::new(None),
            ring: RefCell::new(Vec::new()),
        })
    }
}

impl Drop for WebPage {
    /// A torn-down page leaves the page behind the dialog usable.
    fn drop(&mut self) {
        if self.open.get() {
            self.hide_panel();
        }
    }
}

fn warn(message: &str) {
    console::warn_1(&JsValue::from_str(message));
}

fn warn_error(what: &str, error: &JsValue) {
    console::warn_2(&JsValue::from_str(what), error);
}

fn element(id: &str) -> Option<Element> {
    dom::by_id::<Element>(id)
}

/// `element[name]`.
fn get(element: &Element, name: &str) -> JsValue {
    Reflect::get(element, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

/// `element[name] = value`, the way the old script writes `value`, `checked`, `hidden` and
/// `disabled`: as properties.
fn set(element: &Element, name: &str, value: &JsValue) {
    if let Err(error) = Reflect::set(element, &JsValue::from_str(name), value) {
        warn_error(name, &error);
    }
}

fn text_of(element: &Element, name: &str) -> String {
    get(element, name).as_string().unwrap_or_default()
}

fn children_of(parent: &Element) -> Vec<Element> {
    let list = parent.children();
    (0..list.length())
        .filter_map(|index| list.item(index))
        .collect()
}

/// `_focusElementWithoutScroll`: `focus({ preventScroll: true })`, then plain `focus()` when that
/// throws. `false` when the element has no `focus` function or both calls throw.
fn focus_without_scroll(element: &Element) -> bool {
    let Ok(function) = Reflect::get(element, &JsValue::from_str("focus")) else {
        return false;
    };
    let Some(function) = function.dyn_ref::<Function>() else {
        return false;
    };
    let options = js_sys::Object::new();
    let marked = Reflect::set(
        &options,
        &JsValue::from_str("preventScroll"),
        &JsValue::TRUE,
    );
    if marked.is_ok() && function.call1(element, &options).is_ok() {
        return true;
    }
    function.call0(element).is_ok()
}

/// `element.focus()`, for the places where the old script calls it bare.
fn focus_plain(element: &Element) {
    if let Some(html) = element.dyn_ref::<HtmlElement>()
        && let Err(error) = html.focus()
    {
        warn_error("focus", &error);
    }
}

fn document_contains(node: &Element) -> bool {
    dom::document()
        .map(|document| {
            let node: &web_sys::Node = node.as_ref();
            document.contains(Some(node))
        })
        .unwrap_or(false)
}

/// `_safelySetInert`: the property where there is one, the attribute where the property throws.
fn set_inert(target: &Element, on: bool) {
    if Reflect::set(target, &JsValue::from_str("inert"), &JsValue::from_bool(on)).is_err() {
        if on {
            dom::set_attr(target, "inert", "");
        } else {
            dom::remove_attr(target, "inert");
        }
    }
}

/// `_setContainerSiblingsInert`: everything in the container that is not on the path to the panel.
fn set_siblings_inert(container: &Element, modal: &Element, on: bool) {
    let container_node: &web_sys::Node = container.as_ref();
    let modal_node: &web_sys::Node = modal.as_ref();
    if !container_node.contains(Some(modal_node)) {
        for child in children_of(container) {
            if &child != modal {
                set_inert(&child, on);
            }
        }
        return;
    }
    let mut path = modal.clone();
    while &path != container {
        let Some(parent) = path.parent_element() else {
            return;
        };
        for sibling in children_of(&parent) {
            if sibling != path {
                set_inert(&sibling, on);
            }
        }
        path = parent;
    }
}

fn kind_of_list(id: &str) -> Option<PromptKind> {
    PromptKind::ALL
        .into_iter()
        .find(|kind| kind.ids().list == id)
}

fn list_of(kind: PromptKind) -> Option<Element> {
    element(kind.ids().list)
}

fn boxes_of(row: &Element) -> Vec<Element> {
    dom::query_all_in(row, "input, textarea")
}

fn field_at(kind: PromptKind, place: usize) -> Option<BoxField> {
    match (kind, place) {
        (PromptKind::Followups, 0) => Some(BoxField::Text),
        (PromptKind::Presets, 0) => Some(BoxField::Phase),
        (PromptKind::Presets, 1) => Some(BoxField::Label),
        (PromptKind::Presets, 2) => Some(BoxField::Suffix),
        _ => None,
    }
}

fn place_of(kind: PromptKind, field: BoxField) -> usize {
    match (kind, field) {
        (PromptKind::Followups, _) | (PromptKind::Presets, BoxField::Phase | BoxField::Text) => 0,
        (PromptKind::Presets, BoxField::Label) => 1,
        (PromptKind::Presets, BoxField::Suffix) => 2,
    }
}

/// Where in the list the event happened: the row, the box and the button.
fn row_target(list: &Element, kind: PromptKind, target: &Element) -> Option<RowTarget> {
    let row = target.closest("li.prompt-row").ok().flatten()?;
    let index = children_of(list).iter().position(|child| child == &row)?;
    let field = boxes_of(&row)
        .iter()
        .position(|candidate| candidate == target)
        .and_then(|place| field_at(kind, place));
    let action = target
        .closest("button[data-action]")
        .ok()
        .flatten()
        .and_then(|button| button.get_attribute("data-action"))
        .and_then(|name| RowAction::from_name(&name));
    Some(RowTarget {
        index,
        field,
        action,
    })
}

/// What the dialog reads of an event: `e.target.id`, `.checked`, `.value`, and the first file.
fn read_target(event: &Event, at: Where, on: On) -> Target {
    let mut target = Target::default();
    let Some(source) = event
        .target()
        .and_then(|source| source.dyn_into::<Element>().ok())
    else {
        return target;
    };
    target.id = source.id();
    target.checked = get(&source, "checked").is_truthy();
    target.value = text_of(&source, "value");
    if let Where::Element(id) = at {
        if on == On::Change && id == "custom-sound-input" {
            target.file = picked_file(&source, id);
        }
        if let Some(kind) = kind_of_list(id)
            && let Some(list) = element(id)
        {
            target.row = row_target(&list, kind, &source);
        }
    }
    target
}

/// `target.files && target.files[0]`, where the target is the file box itself or, failing that,
/// the box that has the listener.
fn picked_file(source: &Element, listener_id: &str) -> Option<PickedFile> {
    let input = source
        .dyn_ref::<HtmlInputElement>()
        .cloned()
        .or_else(|| dom::by_id::<HtmlInputElement>(listener_id))?;
    let file = input.files()?.get(0)?;
    Some(PickedFile {
        name: file.name(),
        size: file.size(),
        mime: file.type_(),
        file: Some(file),
    })
}

fn event_target(at: Where) -> Option<EventTarget> {
    match at {
        Where::Element(id) => dom::by_id::<EventTarget>(id),
        Where::Document => dom::document().ok().map(Into::into),
        Where::Window => dom::window().ok().map(Into::into),
    }
}

/// The message of the error that a failed `JSON.parse` threw.
fn error_message(error: &JsValue) -> String {
    Reflect::get(error, &JsValue::from_str("message"))
        .ok()
        .and_then(|message| message.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

fn make_svg(tag: &str, attributes: &[(&str, &str)]) -> Result<Element, WebError> {
    let shape = dom::document()?
        .create_element_ns(Some(SVG_NAMESPACE), tag)
        .map_err(|error| WebError::from_js(&error))?;
    for (name, value) in attributes {
        dom::set_attr(&shape, name, value);
    }
    Ok(shape)
}

/// `_promptButton`.
fn prompt_button(action: RowAction) -> Result<Element, WebError> {
    let button = dom::create("button")?;
    dom::set_attr(&button, "type", "button");
    button.set_class_name("prompt-row-btn");
    dom::set_attr(&button, "data-action", action.name());
    let icon = make_svg(
        "svg",
        &[
            ("class", "prompt-row-icon"),
            ("viewBox", "0 0 24 24"),
            ("fill", "none"),
            ("stroke", "currentColor"),
            ("stroke-width", "2"),
            ("stroke-linecap", "round"),
            ("stroke-linejoin", "round"),
            ("aria-hidden", "true"),
            ("focusable", "false"),
        ],
    )?;
    let shapes: &[(&str, &[(&str, &str)])] = match action {
        RowAction::Up => &[("polyline", &[("points", "18 15 12 9 6 15")])],
        RowAction::Down => &[("polyline", &[("points", "6 9 12 15 18 9")])],
        RowAction::Remove => &[
            (
                "line",
                &[("x1", "18"), ("y1", "6"), ("x2", "6"), ("y2", "18")],
            ),
            (
                "line",
                &[("x1", "6"), ("y1", "6"), ("x2", "18"), ("y2", "18")],
            ),
        ],
    };
    for (tag, attributes) in shapes {
        append(&icon, &make_svg(tag, attributes)?)?;
    }
    append(&button, &icon)?;
    Ok(button)
}

fn append(parent: &Element, child: &Element) -> Result<(), WebError> {
    parent
        .append_child(child)
        .map(|_| ())
        .map_err(|error| WebError::from_js(&error))
}

fn make_with_class(tag: &str, class: &str) -> Result<Element, WebError> {
    let created = dom::create(tag)?;
    created.set_class_name(class);
    Ok(created)
}

/// `makeBox`: one box of a row.
fn make_box(kind: PromptKind, tag: &str, limit: usize, text: &str) -> Result<Element, WebError> {
    let described_by = match kind {
        PromptKind::Followups => "resubmit-followups-intro",
        PromptKind::Presets => "suffix-presets-intro",
    };
    let made = make_with_class(tag, "setting-input")?;
    if tag == "textarea" {
        dom::set_attr(&made, "rows", "2");
    } else {
        dom::set_attr(&made, "type", "text");
    }
    dom::set_attr(&made, "maxlength", &limit.to_string());
    dom::set_attr(&made, "aria-describedby", described_by);
    if tag == "input" {
        for name in ["autocomplete", "autocapitalize", "autocorrect"] {
            dom::set_attr(&made, name, "off");
        }
        dom::set_attr(&made, "spellcheck", "false");
    }
    set(&made, "value", &JsValue::from_str(text));
    Ok(made)
}

/// `caption`: a label with its title above the box.
fn caption(made: &Element) -> Result<Element, WebError> {
    let label = make_with_class("label", "prompt-field")?;
    append(&label, &make_with_class("span", "prompt-field-title")?)?;
    append(&label, made)?;
    Ok(label)
}

/// `_buildPromptRow`.
fn build_row(kind: PromptKind, value: &RowValue) -> Result<Element, WebError> {
    use aiia_ui_core::settings_rules::{PRESET_LABEL_MAX, PRESET_PHASE_MAX, PROMPT_TEXT_MAX};
    let row = make_with_class("li", "prompt-row")?;
    let head = make_with_class("div", "prompt-row-head")?;
    append(&head, &make_with_class("span", "prompt-row-title")?)?;
    let actions = make_with_class("div", "prompt-row-actions")?;
    for action in RowAction::ALL {
        append(&actions, &prompt_button(action)?)?;
    }
    append(&head, &actions)?;
    append(&row, &head)?;
    let boxes = make_with_class("div", "prompt-row-boxes")?;
    match value {
        RowValue::Sentence(text) => {
            append(&boxes, &make_box(kind, "textarea", PROMPT_TEXT_MAX, text)?)?;
        }
        RowValue::Preset {
            phase,
            label,
            suffix,
        } => {
            dom::set_attr(&boxes, "role", "group");
            let conditions = make_with_class("div", "prompt-preset-conditions")?;
            let phase_box = make_box(kind, "input", PRESET_PHASE_MAX, phase)?;
            let label_box = make_box(kind, "input", PRESET_LABEL_MAX, label)?;
            append(&conditions, &caption(&phase_box)?)?;
            append(&conditions, &caption(&label_box)?)?;
            append(&boxes, &conditions)?;
            let suffix_box = make_box(kind, "textarea", PROMPT_TEXT_MAX, suffix)?;
            append(&boxes, &caption(&suffix_box)?)?;
        }
    }
    append(&row, &boxes)?;
    Ok(row)
}

fn row_at(kind: PromptKind, index: usize) -> Option<Element> {
    children_of(&list_of(kind)?).into_iter().nth(index)
}

fn button_of(row: &Element, action: RowAction) -> Option<Element> {
    dom::query_in(row, &format!("button[data-action=\"{}\"]", action.name()))
}

impl SettingsPage for WebPage {
    fn wire(&self, handler: Handler) {
        *self.handler.borrow_mut() = Some(Rc::clone(&handler));
        let sound_ready = SOUND_IDS.iter().all(|id| element(id).is_some());
        let mut listeners = self.listeners.borrow_mut();
        for binding in BINDINGS {
            if let Where::Element(id) = binding.at
                && SOUND_IDS[..3].contains(&id)
                && !sound_ready
            {
                continue;
            }
            let Some(target) = event_target(binding.at) else {
                continue;
            };
            let handler = Rc::clone(&handler);
            let (at, on, stop, build) = (binding.at, binding.on, binding.stop, binding.build);
            let added = Listener::add(&target, on.name(), move |event: Event| {
                if stop {
                    event.stop_propagation();
                }
                if let Some(made) = build(&read_target(&event, at, on)) {
                    handler(made);
                }
            });
            match added {
                Ok(listener) => listeners.push(listener),
                Err(error) => warn(&format!("Cannot listen for {}: {error}", on.name())),
            }
        }
        // The old script marks the elements that it has wired, so that a second call does not
        // wire them twice. The marks stay for anything that reads them.
        if let Some(panel) = element(PANEL) {
            dom::set_attr(&panel, "data-aiia-backdrop-wired", "1");
        }
        if sound_ready && let Some(input) = element(SOUND_IDS[0]) {
            dom::set_attr(&input, "data-aiia-wired", "1");
        }
    }

    fn listen_keys(&self, on: bool) {
        self.keys_on.set(on);
        if !on || self.keys.borrow().is_some() {
            return;
        }
        let Some(handler) = self.handler.borrow().clone() else {
            return;
        };
        let Ok(document) = dom::document() else {
            return;
        };
        let gate = Rc::clone(&self.keys_on);
        let target: &EventTarget = document.as_ref();
        let added = Listener::add(target, "keydown", move |event: KeyboardEvent| {
            if !gate.get() {
                return;
            }
            let key = KeyInfo {
                key: event.key(),
                is_composing: event.is_composing(),
                key_code: event.key_code(),
                shift: event.shift_key(),
            };
            if handler(DialogEvent::Key(key)) {
                event.prevent_default();
            }
        });
        match added {
            Ok(listener) => *self.keys.borrow_mut() = Some(listener),
            Err(error) => warn(&format!("Cannot listen for keys in the dialog: {error}")),
        }
    }

    fn has(&self, id: &str) -> bool {
        element(id).is_some()
    }

    fn set_checked(&self, id: &str, on: bool) {
        if let Some(found) = element(id) {
            set(&found, "checked", &JsValue::from_bool(on));
        }
    }

    fn set_value(&self, id: &str, value: &str) {
        if let Some(found) = element(id) {
            set(&found, "value", &JsValue::from_str(value));
        }
    }

    fn value(&self, id: &str) -> Option<String> {
        element(id).and_then(|found| get(&found, "value").as_string())
    }

    fn set_text(&self, id: &str, text: &str) {
        if let Some(found) = element(id) {
            dom::set_text(found.as_ref(), text);
        }
    }

    fn set_text_of_first(&self, selector: &str, text: &str) {
        if let Some(found) = dom::query::<Element>(selector) {
            dom::set_text(found.as_ref(), text);
        }
    }

    fn set_html(&self, id: &str, html: &TrustedHtml) {
        if let Some(found) = element(id) {
            dom::set_html(&found, html);
        }
    }

    fn set_hidden(&self, id: &str, hidden: bool) {
        if let Some(found) = element(id) {
            set(&found, "hidden", &JsValue::from_bool(hidden));
        }
    }

    fn set_disabled(&self, id: &str, disabled: bool) {
        if let Some(found) = element(id) {
            set(&found, "disabled", &JsValue::from_bool(disabled));
        }
    }

    fn is_disabled(&self, id: &str) -> Option<bool> {
        element(id).map(|found| get(&found, "disabled").is_truthy())
    }

    fn set_attr(&self, id: &str, name: &str, value: Option<&str>) {
        if let Some(found) = element(id) {
            match value {
                Some(value) => dom::set_attr(&found, name, value),
                None => dom::remove_attr(&found, name),
            }
        }
    }

    fn attr(&self, id: &str, name: &str) -> Option<String> {
        element(id).and_then(|found| dom::attr(&found, name))
    }

    fn set_class(&self, id: &str, class: &str, on: bool) {
        if let Some(found) = element(id) {
            dom::toggle_class(&found, class, on);
        }
    }

    fn set_span_text(&self, id: &str, text: &str) -> bool {
        let Some(found) = element(id) else {
            return false;
        };
        match dom::query_in::<Element>(&found, "span") {
            Some(span) => {
                dom::set_text(span.as_ref(), text);
                true
            }
            None => false,
        }
    }

    fn options(&self, id: &str) -> Vec<String> {
        element(id)
            .map(|found| {
                dom::query_all_in(&found, "option")
                    .iter()
                    .map(|option| text_of(option, "value"))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn show_panel(&self) -> bool {
        let Some(panel) = dom::by_id::<HtmlElement>(PANEL) else {
            return false;
        };
        if let Some(container) = dom::query::<HtmlElement>(CONTAINER) {
            dom::set_style(&container, "overflow", "visible");
            set_siblings_inert(&container, &panel, true);
        }
        dom::remove_class(&panel, "hidden");
        dom::set_style(&panel, "display", "flex");
        self.open.set(true);
        true
    }

    fn hide_panel(&self) {
        if let Some(panel) = dom::by_id::<HtmlElement>(PANEL) {
            if let Some(container) = dom::query::<HtmlElement>(CONTAINER) {
                dom::remove_style(&container, "overflow");
                set_siblings_inert(&container, &panel, false);
            }
            dom::add_class(&panel, "hidden");
            dom::set_style(&panel, "display", "none");
        }
        self.open.set(false);
    }

    fn remember_focus(&self) {
        let active = dom::document()
            .ok()
            .and_then(|document| document.active_element());
        *self.previous_focus.borrow_mut() = active;
    }

    fn restore_focus(&self) {
        let previous = self.previous_focus.borrow_mut().take();
        if let Some(previous) = previous
            && document_contains(&previous)
            && focus_without_scroll(&previous)
        {
            return;
        }
        if let Some(button) = element(BUTTON) {
            focus_without_scroll(&button);
        }
    }

    fn find_first_control(&self) -> bool {
        let found =
            element(PANEL).and_then(|panel| dom::query_in::<Element>(&panel, FIRST_CONTROL));
        let any = found.is_some();
        *self.first_control.borrow_mut() = found;
        any
    }

    fn focus_first_control(&self) -> bool {
        let Some(control) = self.first_control.borrow().clone() else {
            return false;
        };
        let Some(panel) = element(PANEL) else {
            return false;
        };
        let control_node: &web_sys::Node = control.as_ref();
        let panel_node: &web_sys::Node = panel.as_ref();
        let hidden_inline = panel.dyn_ref::<HtmlElement>().is_some_and(|html| {
            html.style()
                .get_property_value("display")
                .is_ok_and(|display| display == "none")
        });
        if !document_contains(&panel)
            || !panel_node.contains(Some(control_node))
            || dom::has_class(&panel, "hidden")
            || dom::attr(&panel, "aria-hidden").as_deref() == Some("true")
            || hidden_inline
            || !document_contains(&control)
        {
            return false;
        }
        focus_without_scroll(&control)
    }

    fn tab_ring(&self) -> (Vec<Focusable>, Option<usize>) {
        let Some(panel) = element(PANEL) else {
            return (Vec::new(), None);
        };
        let nodes = dom::query_all_in(&panel, TAB_SELECTOR);
        let ring = nodes
            .iter()
            .map(|node| Focusable {
                // `el.offsetParent === null`: a control that is not drawn has none.
                rendered: !get(node, "offsetParent").is_null(),
                aria_hidden: node.has_attribute("aria-hidden"),
            })
            .collect();
        let active = dom::document()
            .ok()
            .and_then(|document| document.active_element())
            .and_then(|active| nodes.iter().position(|node| node == &active));
        *self.ring.borrow_mut() = nodes;
        (ring, active)
    }

    fn focus_ring_end(&self, first: bool) {
        let ring = self.ring.borrow();
        let mut counted = ring.iter().filter(|node| {
            !get(node, "offsetParent").is_null() && !node.has_attribute("aria-hidden")
        });
        let chosen = if first {
            counted.next()
        } else {
            counted.next_back()
        };
        if let Some(node) = chosen {
            focus_plain(node);
        }
    }

    fn secure_context(&self) -> Option<bool> {
        let window = dom::window().ok()?;
        Reflect::get(&window, &JsValue::from_str("isSecureContext"))
            .ok()?
            .as_bool()
    }

    fn origin(&self) -> String {
        dom::window()
            .ok()
            .and_then(|window| window.location().origin().ok())
            .unwrap_or_default()
    }

    fn confirm(&self, message: &str) -> bool {
        match dom::window() {
            Ok(window) => window.confirm_with_message(message).unwrap_or(true),
            Err(_) => true,
        }
    }

    fn config_lang(&self) -> Option<String> {
        aiia_ui_web::env::window_text("AIIA_CONFIG_LANG")
    }

    fn set_config_lang(&self, lang: &str) {
        let Ok(window) = dom::window() else {
            return;
        };
        if let Err(error) = Reflect::set(
            &window,
            &JsValue::from_str("AIIA_CONFIG_LANG"),
            &JsValue::from_str(lang),
        ) {
            warn_error("AIIA_CONFIG_LANG", &error);
        }
    }

    fn copy_text(&self, text: &str) -> LocalFuture<bool> {
        let pending = clipboard::begin_write(text);
        Box::pin(async move { pending.finish().await })
    }

    fn json_error(&self, text: &str) -> Option<String> {
        js_sys::JSON::parse(text)
            .err()
            .map(|error| error_message(&error))
    }

    fn response_json_error(&self, text: &str) -> LocalFuture<Option<String>> {
        // A `Response` over the text reads it the way the answer of `fetch` does, so the engine
        // words the failure in its own way, as it did for the old script.
        let promise = web_sys::Response::new_with_opt_str(Some(text))
            .ok()
            .and_then(|response| response.json().ok());
        Box::pin(async move {
            wasm_bindgen_futures::JsFuture::from(promise?)
                .await
                .err()
                .map(|error| error_message(&error))
        })
    }

    fn warn(&self, message: &str) {
        warn(message);
    }

    fn error(&self, message: &str) {
        console::error_1(&JsValue::from_str(message));
    }

    fn row_count(&self, kind: PromptKind) -> Option<usize> {
        list_of(kind).map(|list| children_of(&list).len())
    }

    fn fill_rows(&self, kind: PromptKind, rows: &[RowValue]) {
        let Some(list) = list_of(kind) else {
            return;
        };
        dom::clear(list.as_ref());
        for value in rows {
            match build_row(kind, value) {
                Ok(row) => {
                    if let Err(error) = append(&list, &row) {
                        warn(&format!("Cannot add a row: {error}"));
                    }
                }
                Err(error) => warn(&format!("Cannot build a row: {error}")),
            }
        }
    }

    fn append_row(&self, kind: PromptKind, row: &RowValue) {
        let Some(list) = list_of(kind) else {
            return;
        };
        match build_row(kind, row) {
            Ok(built) => {
                if let Err(error) = append(&list, &built) {
                    warn(&format!("Cannot add a row: {error}"));
                }
            }
            Err(error) => warn(&format!("Cannot build a row: {error}")),
        }
    }

    fn remove_row(&self, kind: PromptKind, index: usize) {
        if let Some(row) = row_at(kind, index) {
            row.remove();
        }
    }

    fn move_row(&self, kind: PromptKind, from: usize, to: usize) {
        let Some(list) = list_of(kind) else {
            return;
        };
        let rows = children_of(&list);
        let (Some(row), Some(anchor)) = (rows.get(from), rows.get(to)) else {
            return;
        };
        // `insertBefore(row, up ? rows[to] : rows[to].nextSibling)`.
        let before: Option<web_sys::Node> = if to < from {
            Some(anchor.clone().into())
        } else {
            anchor.next_sibling()
        };
        if let Err(error) = list.insert_before(row, before.as_ref()) {
            warn_error("insertBefore", &error);
        }
    }

    fn row_boxes(&self, kind: PromptKind) -> Option<Vec<Vec<String>>> {
        let list = list_of(kind)?;
        Some(
            children_of(&list)
                .iter()
                .map(|row| {
                    boxes_of(row)
                        .iter()
                        .map(|found| text_of(found, "value"))
                        .collect()
                })
                .collect(),
        )
    }

    fn set_row_box(&self, kind: PromptKind, index: usize, field: BoxField, text: &str) {
        let Some(row) = row_at(kind, index) else {
            return;
        };
        if let Some(found) = boxes_of(&row).get(place_of(kind, field)) {
            set(found, "value", &JsValue::from_str(text));
        }
    }

    fn sync_rows(&self, kind: PromptKind, rows: &[RowSync], fields: &FieldTexts) {
        let Some(list) = list_of(kind) else {
            return;
        };
        for (row, sync) in children_of(&list).iter().zip(rows) {
            if let Some(title) = dom::query_in::<Element>(row, ".prompt-row-title") {
                dom::set_text(title.as_ref(), &sync.title);
            }
            for (action, text) in [
                (RowAction::Up, &sync.up),
                (RowAction::Down, &sync.down),
                (RowAction::Remove, &sync.remove),
            ] {
                if let Some(button) = button_of(row, action) {
                    dom::set_attr(&button, "aria-label", text);
                    dom::set_attr(&button, "title", text);
                    let at_edge = match action {
                        RowAction::Up => Some(sync.up_at_edge),
                        RowAction::Down => Some(sync.down_at_edge),
                        RowAction::Remove => None,
                    };
                    if let Some(at_edge) = at_edge {
                        dom::set_attr(
                            &button,
                            "aria-disabled",
                            if at_edge { "true" } else { "false" },
                        );
                    }
                }
            }
            let boxes = boxes_of(row);
            match fields {
                FieldTexts::Followups { placeholder } => {
                    if let Some(sentence) = boxes.first() {
                        dom::set_attr(sentence, "aria-label", &sync.title);
                        dom::set_attr(sentence, "placeholder", placeholder);
                    }
                }
                FieldTexts::Presets {
                    phase,
                    label,
                    suffix,
                    phase_placeholder,
                    label_placeholder,
                    suffix_placeholder,
                } => {
                    if let Some(group) = dom::query_in::<Element>(row, ".prompt-row-boxes") {
                        dom::set_attr(&group, "aria-label", &sync.title);
                    }
                    let captions = dom::query_all_in(row, ".prompt-field-title");
                    for (found, text) in captions.iter().zip([phase, label, suffix]) {
                        dom::set_text(found.as_ref(), text);
                    }
                    for (found, text) in
                        boxes
                            .iter()
                            .zip([phase_placeholder, label_placeholder, suffix_placeholder])
                    {
                        dom::set_attr(found, "placeholder", text);
                    }
                }
            }
        }
    }

    fn focus_prompt(&self, kind: PromptKind, target: Focus) {
        let found = match target {
            Focus::Add => element(kind.ids().add),
            Focus::FirstBox(index) => {
                row_at(kind, index).and_then(|row| boxes_of(&row).into_iter().next())
            }
            Focus::Button { row, action } => {
                row_at(kind, row).and_then(|row| button_of(&row, action))
            }
        };
        if let Some(found) = found {
            focus_plain(&found);
        }
    }
}
