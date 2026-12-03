//! The tri-state panel of the page: a block of the shell that shows nothing in its default state,
//! `ready`, and a skeleton, a loading text, an empty text or an error with actions in the others.
//! CSS picks the branch from `data-state`, `data-error-mode` and `data-empty-mode` on the root.
//!
//! [`Controller`] is `TriStatePanelController`: it writes the attributes and follows a content
//! state machine. [`mount`] is the bootstrap script: it reads the overrides of the address and
//! builds the controller over a [`PanelDom`]. The rules are in [`aiia_ui_core::tri_state`]. The
//! web implementation is [`WebPanel`], and [`doubles::FakePanel`] stands in on the host.

use std::any::Any;
use std::rc::Rc;

use aiia_ui_core::state_machine::{Kind, Machine, Unsubscribe, content_status};
use aiia_ui_core::tri_state::{
    ACTION_ATTRIBUTE, DEFAULT_EMPTY_MODE, DEFAULT_ERROR_MODE, DEFAULT_STATE, DebugOverrides,
    EMPTY_MODES, ERROR_MODES, PARAM_EMPTY_MODE, PARAM_ERROR_MODE, PARAM_STATE, READY_EVENT, STATES,
    VERSION, first_state, is_empty_mode, is_error_mode, mounted_line, or_default, state_aria,
};
use aiia_ui_web::dom;
use aiia_ui_web::env;
use aiia_ui_web::events::{Listener, dispatch_custom};
use js_sys::{Array, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, Event, HtmlElement, console};

use crate::app_ctx::AppCtx;

/// The extension point of the old bootstrap: an object on `window` whose methods are named like
/// the actions. Nothing in the page sets it.
const ACTION_TABLE: &str = "AIIA_TRI_STATE_PANEL_ACTIONS";

/// The three `data-*` attributes of the root that the controller owns. The names are those of
/// `dataset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Data {
    State,
    ErrorMode,
    EmptyMode,
}

impl Data {
    /// The name on `dataset`.
    pub fn dataset(self) -> &'static str {
        match self {
            Self::State => "state",
            Self::ErrorMode => "errorMode",
            Self::EmptyMode => "emptyMode",
        }
    }

    /// The attribute that `dataset` reads and writes.
    pub fn attribute(self) -> &'static str {
        match self {
            Self::State => "data-state",
            Self::ErrorMode => "data-error-mode",
            Self::EmptyMode => "data-empty-mode",
        }
    }
}

/// What the page knows of a click beyond its action. The old handler got `{ event,
/// sourceElement, controller }`. The Rust page has no object for the controller to give.
#[derive(Debug, Default, Clone)]
pub struct ClickMeta {
    pub event: Option<Event>,
    pub source: Option<Element>,
}

/// Called with the action of a click on an element of the panel.
pub type ClickHandler = Rc<dyn Fn(&str, &ClickMeta)>;

/// What a [`Controller`] does to the root element.
pub trait PanelDom {
    /// `rootEl.dataset[key]`.
    fn data(&self, key: Data) -> Option<String>;
    /// `rootEl.dataset[key] = value`.
    fn set_data(&self, key: Data, value: &str);
    /// `rootEl.setAttribute(name, value)`.
    fn set_attr(&self, name: &str, value: &str);
    /// `rootEl.addEventListener('click', ...)`. The handler gets the action of the element with
    /// `data-tsp-action` that the click hit inside the root, when that action is not empty.
    /// Dropping the result removes the listener.
    fn listen_click(&self, handler: ClickHandler) -> Box<dyn Any>;
}

/// The options of the old constructor. A first state or mode that is not text in the old script is
/// `None` here.
#[derive(Default)]
pub struct Options {
    pub initial_state: Option<String>,
    pub initial_error_mode: Option<String>,
    pub initial_empty_mode: Option<String>,
    pub state_machine: Option<Rc<Machine>>,
    pub on_action: Option<ClickHandler>,
}

/// `setState`: the attributes go in the order of the old script.
fn write_state(dom: &dyn PanelDom, state: &str) -> bool {
    let Some(aria) = state_aria(state) else {
        return false;
    };
    dom.set_data(Data::State, state);
    dom.set_attr("role", aria.role);
    dom.set_attr("aria-live", aria.live);
    dom.set_attr("aria-busy", aria.busy);
    true
}

/// `TriStatePanelController`. Dropping it is `dispose()`: the machine is left, then the click
/// listener is removed.
pub struct Controller {
    dom: Rc<dyn PanelDom>,
    unsubscribe: Option<Unsubscribe>,
    _click: Box<dyn Any>,
}

impl Controller {
    pub fn new(dom: Rc<dyn PanelDom>, options: Options) -> Self {
        let on_action: ClickHandler = options.on_action.unwrap_or_else(|| Rc::new(|_, _| {}));
        let click = dom.listen_click(on_action);
        let mut controller = Self {
            dom,
            unsubscribe: None,
            _click: click,
        };

        if let Some(mode) = options
            .initial_error_mode
            .as_deref()
            .filter(|mode| !mode.is_empty())
        {
            controller.set_error_mode(mode);
        }
        if let Some(mode) = options
            .initial_empty_mode
            .as_deref()
            .filter(|mode| !mode.is_empty())
        {
            controller.set_empty_mode(mode);
        }

        if let Some(machine) = &options.state_machine {
            let sink = controller.dom.clone();
            controller.unsubscribe = Some(machine.on_change(Rc::new(move |_previous, next| {
                write_state(&*sink, next);
            })));
            controller.set_state(&machine.status());
        }

        let current = controller.dom.data(Data::State);
        if let Some(state) = first_state(options.initial_state.as_deref(), current.as_deref()) {
            controller.set_state(state);
        }
        controller
    }

    /// `setState`: false, and no change, for a word that is no state.
    pub fn set_state(&self, state: &str) -> bool {
        write_state(&*self.dom, state)
    }

    /// `getState`.
    pub fn state(&self) -> String {
        or_default(self.dom.data(Data::State).as_deref(), DEFAULT_STATE).to_owned()
    }

    /// `setErrorMode`.
    pub fn set_error_mode(&self, mode: &str) -> bool {
        if !is_error_mode(mode) {
            return false;
        }
        self.dom.set_data(Data::ErrorMode, mode);
        true
    }

    /// `getErrorMode`.
    pub fn error_mode(&self) -> String {
        or_default(
            self.dom.data(Data::ErrorMode).as_deref(),
            DEFAULT_ERROR_MODE,
        )
        .to_owned()
    }

    /// `setEmptyMode`.
    pub fn set_empty_mode(&self, mode: &str) -> bool {
        if !is_empty_mode(mode) {
            return false;
        }
        self.dom.set_data(Data::EmptyMode, mode);
        true
    }

    /// `getEmptyMode`.
    pub fn empty_mode(&self) -> String {
        or_default(
            self.dom.data(Data::EmptyMode).as_deref(),
            DEFAULT_EMPTY_MODE,
        )
        .to_owned()
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        if let Some(unsubscribe) = self.unsubscribe.take() {
            unsubscribe.call();
        }
    }
}

/// What [`mount`] built. The page keeps it until the teardown.
pub struct Mounted {
    pub controller: Controller,
    pub machine: Option<Rc<Machine>>,
}

impl Mounted {
    /// The line that the old bootstrap logged at the debug level.
    pub fn line(&self) -> String {
        mounted_line(
            &self.controller.state(),
            &self.controller.error_mode(),
            &self.controller.empty_mode(),
        )
    }
}

/// `mountController`, after the machine and the overrides are known. The first state is the one
/// of the address or `ready`, and a state from the address also moves the machine, silently, so
/// that the machine and the panel agree.
pub fn mount(
    dom: Rc<dyn PanelDom>,
    machine: Option<Rc<Machine>>,
    debug: &DebugOverrides,
    on_action: ClickHandler,
) -> Mounted {
    let controller = Controller::new(
        dom,
        Options {
            initial_state: Some(
                debug
                    .state
                    .clone()
                    .unwrap_or_else(|| DEFAULT_STATE.to_owned()),
            ),
            initial_error_mode: debug.error_mode.clone(),
            initial_empty_mode: debug.empty_mode.clone(),
            state_machine: machine.clone(),
            on_action: Some(on_action),
        },
    );
    if let (Some(state), Some(machine)) = (&debug.state, &machine) {
        // The state is on the list, so the table has it. The old script swallowed a refusal.
        let _ = machine.reset(state);
    }
    Mounted {
        controller,
        machine,
    }
}

/// The `init` of slice S10 for the panel: read the address, mount, log, and announce.
pub fn init(ctx: &AppCtx) {
    let root = ctx.els().aiia_tri_state_panel.clone();
    let search = env::location_search();
    let param = |name: &str| env::query_param(&search, name);
    let debug = DebugOverrides::from_params(
        param(PARAM_STATE).as_deref(),
        param(PARAM_ERROR_MODE).as_deref(),
        param(PARAM_EMPTY_MODE).as_deref(),
    );
    let machine = match Machine::new(Kind::Content, content_status::READY) {
        Ok(machine) => Some(machine),
        Err(error) => {
            console::error_2(
                &JsValue::from_str("[tri-state-panel] createMachine failed:"),
                &JsValue::from_str(&error.to_string()),
            );
            None
        }
    };
    let dom: Rc<dyn PanelDom> = Rc::new(WebPanel { root });
    let mounted = mount(dom, machine, &debug, Rc::new(dispatch_action));
    console::debug_1(&JsValue::from_str(&mounted.line()));
    announce_ready();
    ctx.keep(mounted);
}

/// `dispatchAction`: a method of `window.AIIA_TRI_STATE_PANEL_ACTIONS` named like the action, or
/// a line at the info level.
fn dispatch_action(action: &str, meta: &ClickMeta) {
    let table = web_sys::window()
        .and_then(|window| Reflect::get(&window, &JsValue::from_str(ACTION_TABLE)).ok())
        .filter(|table| !table.is_falsy());
    let method = table.as_ref().and_then(|table| {
        Reflect::get(table, &JsValue::from_str(action))
            .ok()
            .and_then(|method| method.dyn_into::<js_sys::Function>().ok())
    });
    let (Some(table), Some(method)) = (table, method) else {
        console::info_2(
            &JsValue::from_str("[tri-state-panel] unhandled action:"),
            &JsValue::from_str(action),
        );
        return;
    };
    let argument = Object::new();
    let event = meta.event.clone().map_or(JsValue::UNDEFINED, JsValue::from);
    let source = meta
        .source
        .clone()
        .map_or(JsValue::UNDEFINED, JsValue::from);
    set_field(&argument, "event", &event);
    set_field(&argument, "sourceElement", &source);
    if let Err(error) = method.call1(&table, &argument) {
        console::error_3(
            &JsValue::from_str("[tri-state-panel] action handler threw:"),
            &JsValue::from_str(action),
            &error,
        );
    }
}

/// `object[name] = value`. A fresh object takes any field, so a refusal is only logged.
fn set_field(object: &Object, name: &str, value: &JsValue) {
    if let Err(error) = Reflect::set(object, &JsValue::from_str(name), value) {
        console::warn_1(&error);
    }
}

/// The old loader fired `aiia:tri-state-panel-ready` at `document` with the package as its
/// detail. The detail here has the version and the three lists. It has no controller class, which
/// nothing in the page used.
fn announce_ready() {
    let detail = Object::new();
    let frozen = |items: &[&str]| -> JsValue {
        let list: Array = items.iter().map(|item| JsValue::from_str(item)).collect();
        Object::freeze(&list).into()
    };
    let fields = [
        ("VERSION", JsValue::from_str(VERSION)),
        ("VALID_STATES_FROZEN", frozen(&STATES)),
        ("ERROR_MODES_FROZEN", frozen(&ERROR_MODES)),
        ("EMPTY_MODES_FROZEN", frozen(&EMPTY_MODES)),
    ];
    for (name, value) in fields {
        set_field(&detail, name, &value);
    }
    let sent =
        dom::document().and_then(|document| dispatch_custom(&document, READY_EVENT, &detail));
    if let Err(error) = sent {
        console::warn_1(&JsValue::from_str(&format!(
            "{READY_EVENT} was not sent: {error}"
        )));
    }
}

/// The root element in the browser.
pub struct WebPanel {
    root: HtmlElement,
}

impl WebPanel {
    pub fn new(root: HtmlElement) -> Self {
        Self { root }
    }
}

/// `_handleClick`: the element with an action that the click hit, when it is inside the root.
fn clicked_action(root: &Element, event: &Event) -> Option<(String, Element)> {
    let target = event.target()?;
    let target = target.dyn_ref::<Element>()?;
    let source = target.closest(&format!("[{ACTION_ATTRIBUTE}]")).ok()??;
    if !root.contains(Some(&source)) {
        return None;
    }
    let action = dom::attr(&source, ACTION_ATTRIBUTE).filter(|action| !action.is_empty())?;
    Some((action, source))
}

impl PanelDom for WebPanel {
    fn data(&self, key: Data) -> Option<String> {
        dom::attr(&self.root, key.attribute())
    }

    fn set_data(&self, key: Data, value: &str) {
        dom::set_attr(&self.root, key.attribute(), value);
    }

    fn set_attr(&self, name: &str, value: &str) {
        dom::set_attr(&self.root, name, value);
    }

    fn listen_click(&self, handler: ClickHandler) -> Box<dyn Any> {
        let root: Element = self.root.clone().into();
        let listener = Listener::add(&self.root, "click", move |event: Event| {
            if let Some((action, source)) = clicked_action(&root, &event) {
                let meta = ClickMeta {
                    event: Some(event),
                    source: Some(source),
                };
                handler(&action, &meta);
            }
        });
        match listener {
            Ok(listener) => Box::new(listener),
            Err(error) => {
                console::warn_1(&JsValue::from_str(&format!(
                    "Cannot listen to clicks on the panel: {error}"
                )));
                Box::new(())
            }
        }
    }
}

pub mod doubles {
    use std::any::Any;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    use serde_json::{Value, json};

    use super::{ClickHandler, ClickMeta, Data, PanelDom};

    #[derive(Default)]
    struct Inner {
        data: BTreeMap<&'static str, String>,
        attributes: BTreeMap<String, String>,
        trace: Vec<String>,
        clicks: Vec<(u64, ClickHandler)>,
        next: u64,
    }

    /// A panel root that traces every write in the lines of the recorder.
    #[derive(Default, Clone)]
    pub struct FakePanel {
        inner: Rc<RefCell<Inner>>,
    }

    impl FakePanel {
        /// A root that carries these `data-*` values already, which are not traced.
        pub fn new(initial: &[(Data, &str)]) -> Self {
            let panel = Self::default();
            for (key, value) in initial {
                panel
                    .inner
                    .borrow_mut()
                    .data
                    .insert(key.dataset(), (*value).to_owned());
            }
            panel
        }

        pub fn note(&self, line: impl Into<String>) {
            self.inner.borrow_mut().trace.push(line.into());
        }

        /// The lines since the last call.
        pub fn take_trace(&self) -> Vec<String> {
            std::mem::take(&mut self.inner.borrow_mut().trace)
        }

        /// Click an element whose closest `data-tsp-action` is `action`. `None` is a click on
        /// something that has no such ancestor, and an empty action does nothing, as in the page.
        pub fn fire_click(&self, action: Option<&str>) {
            let handlers: Vec<ClickHandler> = self
                .inner
                .borrow()
                .clicks
                .iter()
                .map(|(_, handler)| handler.clone())
                .collect();
            if let Some(action) = action.filter(|action| !action.is_empty()) {
                for handler in handlers {
                    handler(action, &ClickMeta::default());
                }
            }
        }

        /// What the root shows.
        pub fn view(&self) -> Value {
            let inner = self.inner.borrow();
            let data = |key: Data| inner.data.get(key.dataset()).cloned();
            let attribute = |name: &str| inner.attributes.get(name).cloned();
            json!({
                "state": data(Data::State),
                "error_mode": data(Data::ErrorMode),
                "empty_mode": data(Data::EmptyMode),
                "role": attribute("role"),
                "aria_live": attribute("aria-live"),
                "aria_busy": attribute("aria-busy"),
            })
        }
    }

    struct ClickGuard {
        inner: Rc<RefCell<Inner>>,
        id: u64,
    }

    impl Drop for ClickGuard {
        fn drop(&mut self) {
            let mut inner = self.inner.borrow_mut();
            inner.clicks.retain(|(id, _)| *id != self.id);
            inner.trace.push("unlisten click".to_owned());
        }
    }

    impl PanelDom for FakePanel {
        fn data(&self, key: Data) -> Option<String> {
            self.inner.borrow().data.get(key.dataset()).cloned()
        }

        fn set_data(&self, key: Data, value: &str) {
            let mut inner = self.inner.borrow_mut();
            inner
                .trace
                .push(format!("dataset.{}={value}", key.dataset()));
            inner.data.insert(key.dataset(), value.to_owned());
        }

        fn set_attr(&self, name: &str, value: &str) {
            let mut inner = self.inner.borrow_mut();
            inner.trace.push(format!("attr {name}={value}"));
            inner.attributes.insert(name.to_owned(), value.to_owned());
        }

        fn listen_click(&self, handler: ClickHandler) -> Box<dyn Any> {
            let mut inner = self.inner.borrow_mut();
            inner.trace.push("listen click".to_owned());
            let id = inner.next;
            inner.next += 1;
            inner.clicks.push((id, handler));
            Box::new(ClickGuard {
                inner: self.inner.clone(),
                id,
            })
        }
    }
}
