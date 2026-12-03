//! The option boxes above the answer box and the placeholder of the answer box (F-015).
//!
//! The rules and the order of the writes are in [`aiia_ui_core::options_display`], which replays a
//! recording of `multi_task.js`. This file does two jobs. [`WebPage`] draws the boxes and sets the
//! attributes in the document. [`OptionsWidget`] reads the active task, the task list and the
//! saved ticks from [`AppCtx`], at the moment of each call, and hands them to the rules. It keeps
//! no copy of them: the owner of the task list is S2 and the owner of the saved ticks is S3.
//!
//! The widget is the [`OptionsView`] seam, and it is the object that carries out two hooks of the
//! board: the boxes of `config.predefined_options` (`show_options`) and the boxes that were kept for
//! a task that a switch shows (`show_remembered_options`). The boxes of a task whose details came are
//! painted by `DetailsHooks` of S7, through the seam.

use std::rc::Rc;

use aiia_ui_core::options_display::{
    OptionBox, OptionsPage, PLACEHOLDER_KEY, PlaceholderPage, Want, box_id, remembers,
    show_remembered, update_options_display, update_placeholder,
};
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use leptos::prelude::{GetUntracked, WithUntracked, WithValue};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlElement, HtmlInputElement, HtmlTextAreaElement};

use crate::app_ctx::AppCtx;
use crate::boot;
use crate::seams::{BoardHooks, OptionsView};
use crate::state::{OptionSet, TaskId};

/// `container.dataset.renderedSignature`.
const SIGNATURE_ATTRIBUTE: &str = "data-rendered-signature";
/// `container.dataset.renderedTaskId`.
const TASK_ATTRIBUTE: &str = "data-rendered-task-id";
/// The key that a change of language translates the placeholder by.
const I18N_ATTRIBUTE: &str = "data-i18n-placeholder";

/// The container of the boxes, the line under it and the answer box, in the document.
pub struct WebPage {
    container: HtmlElement,
    separator: HtmlElement,
    answer: HtmlTextAreaElement,
}

impl WebPage {
    pub fn new(els: &Els) -> Self {
        Self {
            container: els.options_container.clone(),
            separator: els.separator.clone(),
            answer: els.feedback_text.clone(),
        }
    }
}

fn show_or_hide(element: &HtmlElement, visible: bool) {
    if visible {
        dom::remove_class(element, "hidden");
        dom::add_class(element, "visible");
    } else {
        dom::add_class(element, "hidden");
        dom::remove_class(element, "visible");
    }
}

impl OptionsPage for WebPage {
    fn has_container(&self) -> bool {
        true
    }

    fn rendered_signature(&self) -> Option<String> {
        dom::attr(&self.container, SIGNATURE_ATTRIBUTE)
    }

    fn rendered_task(&self) -> String {
        dom::attr(&self.container, TASK_ATTRIBUTE).unwrap_or_default()
    }

    fn box_states(&self) -> Vec<bool> {
        dom::query_all_in(&self.container, r#"input[type="checkbox"]"#)
            .iter()
            .map(|element| {
                element
                    .dyn_ref::<HtmlInputElement>()
                    .is_some_and(HtmlInputElement::checked)
            })
            .collect()
    }

    fn has_children(&self) -> bool {
        self.container.has_child_nodes()
    }

    fn mark(&self, signature: &str, task: &str) {
        dom::set_attr(&self.container, SIGNATURE_ATTRIBUTE, signature);
        dom::set_attr(&self.container, TASK_ATTRIBUTE, task);
    }

    fn clear(&self) {
        dom::clear(&self.container);
    }

    fn append_box(&self, index: usize, option: &OptionBox<'_>) {
        let Ok(item) = dom::create("div") else {
            return;
        };
        item.set_class_name("option-item");
        let Some(checkbox) = dom::create("input")
            .ok()
            .and_then(|element| element.dyn_into::<HtmlInputElement>().ok())
        else {
            return;
        };
        let id = box_id(index);
        checkbox.set_type("checkbox");
        checkbox.set_id(&id);
        checkbox.set_value(option.value);
        if option.recommended {
            dom::set_attr(&checkbox, "data-recommended", "true");
        }
        if option.checked {
            checkbox.set_checked(true);
        }
        let Ok(label) = dom::create("label") else {
            return;
        };
        // The `for` attribute is what `label.htmlFor` reflects.
        dom::set_attr(&label, "for", &id);
        dom::set_text(&label, option.value);
        if item.append_child(&checkbox).is_err() || item.append_child(&label).is_err() {
            return;
        }
        if let Err(error) = self.container.append_child(&item) {
            web_sys::console::warn_2(&JsValue::from_str("appendChild"), &error);
        }
    }

    fn set_visible(&self, visible: bool) {
        show_or_hide(&self.container, visible);
        show_or_hide(&self.separator, visible);
    }
}

impl PlaceholderPage for WebPage {
    fn has_answer(&self) -> bool {
        true
    }

    fn clear_i18n_key(&self) {
        dom::remove_attr(&self.answer, I18N_ATTRIBUTE);
    }

    fn set_i18n_key(&self, key: &str) {
        dom::set_attr(&self.answer, I18N_ATTRIBUTE, key);
    }

    fn set_placeholder(&self, text: &str) {
        dom::set_attr(&self.answer, "placeholder", text);
    }
}

/// The [`OptionsView`] seam over a page. The page is the document in the browser and a model in
/// the tests of this file.
pub struct OptionsWidget<P> {
    ctx: AppCtx,
    page: P,
}

impl<P> OptionsWidget<P> {
    pub fn new(ctx: AppCtx, page: P) -> Self {
        Self { ctx, page }
    }

    fn active(&self) -> Option<TaskId> {
        self.ctx.active.get_untracked()
    }

    /// `taskOptionsStates[id]`, or none when the task has no saved ticks. A record is not made for
    /// a task that has none.
    fn saved_ticks(&self, id: &TaskId) -> Option<Vec<bool>> {
        self.ctx.per_task.with_value(|records| {
            records
                .get(id)
                .and_then(|local| local.options_state.clone())
        })
    }

    /// `taskOptionSets[id]`.
    fn known_options(&self, id: &TaskId) -> Option<OptionSet> {
        self.ctx
            .per_task
            .with_value(|records| records.get(id).and_then(|local| local.option_set.clone()))
    }
}

impl<P: OptionsPage + PlaceholderPage> OptionsView for OptionsWidget<P> {
    fn show(&self, options: &[String], defaults: &[bool]) {
        let active = self.active();
        let saved = active.as_ref().and_then(|id| self.saved_ticks(id));
        update_options_display(
            &self.page,
            &Want {
                active: active.as_ref().map(TaskId::as_str),
                options,
                defaults,
                saved: saved.as_deref(),
            },
        );
    }

    fn remember(&self, id: &TaskId, options: &[String], defaults: &[bool]) {
        remember_set(&self.ctx, id, options, defaults);
    }

    fn show_remembered(&self) {
        let active = self.active();
        let saved = active.as_ref().and_then(|id| self.saved_ticks(id));
        let known = active.as_ref().and_then(|id| self.known_options(id));
        show_remembered(
            &self.page,
            active.as_ref().map(TaskId::as_str),
            known
                .as_ref()
                .map(|set| (set.options.as_slice(), set.defaults.as_slice())),
            saved.as_deref(),
        );
    }

    fn placeholder(&self, custom: Option<&str>) {
        let seams = self.ctx.seams();
        update_placeholder(&self.page, custom, || {
            Some(seams.translate.t(PLACEHOLDER_KEY, None))
        });
    }
}

impl<P: OptionsPage + PlaceholderPage> BoardHooks for OptionsWidget<P> {
    /// `updateOptionsDisplay(config.predefined_options, config.predefined_options_defaults)` of
    /// `loadConfig`.
    fn show_options(&self, options: &[String], defaults: &[bool]) {
        self.show(options, defaults);
    }

    /// `showRememberedOptionsOfActiveTask`.
    fn show_remembered_options(&self) {
        self.show_remembered();
    }
}

/// `rememberTaskOptionSet`: keep the options of a task for the switch that comes later, when the
/// list of tasks has no options of its own. Only a task that the list has and has not completed
/// keeps them ([`remembers`]). The seam [`OptionsView::remember`] runs it. The driver of S2 calls
/// the seam when the details of a task come, and the recording of `loadTaskDetails` replays this
/// function.
pub fn remember_set(ctx: &AppCtx, id: &TaskId, options: &[String], defaults: &[bool]) {
    let open = ctx
        .tasks
        .with_untracked(|tasks| remembers(id.as_str(), tasks));
    if !open {
        return;
    }
    ctx.with_task_local(id, |local| {
        local.option_set = Some(OptionSet {
            options: options.to_vec(),
            defaults: defaults.to_vec(),
        });
    });
}

/// `init`: put the widget where the other slices find it, and add it to the hooks of the board.
pub fn init(ctx: &AppCtx) {
    let page = WebPage::new(&ctx.els());
    let widget = Rc::new(OptionsWidget::new(*ctx, page));
    ctx.update_seams(|seams| seams.options = widget.clone());
    ctx.seams().hooks.add(widget);
}

fn list_of_text(json: &str) -> Option<Vec<String>> {
    serde_json::from_str(json).ok()
}

fn list_of_flags(json: &str) -> Option<Vec<bool>> {
    serde_json::from_str(json).ok()
}

/// Draw the boxes of the active task. `options_json` is a JSON list of texts and `defaults_json`
/// a JSON list of flags. The browser test calls it. Gives `false` when the page is not running or
/// a list is not JSON of that kind.
#[wasm_bindgen]
pub fn show_options(options_json: &str, defaults_json: &str) -> bool {
    let (Some(ctx), Some(options), Some(defaults)) = (
        boot::running_ctx(),
        list_of_text(options_json),
        list_of_flags(defaults_json),
    ) else {
        return false;
    };
    ctx.seams().options.show(&options, &defaults);
    true
}

/// `rememberTaskOptionSet`, for the browser test. The lists are JSON, as for [`show_options`].
#[wasm_bindgen]
pub fn remember_options(id: &str, options_json: &str, defaults_json: &str) -> bool {
    let (Some(ctx), Some(options), Some(defaults)) = (
        boot::running_ctx(),
        list_of_text(options_json),
        list_of_flags(defaults_json),
    ) else {
        return false;
    };
    ctx.seams()
        .options
        .remember(&TaskId::from(id), &options, &defaults);
    true
}

/// `showRememberedOptionsOfActiveTask`, for the browser test.
#[wasm_bindgen]
pub fn show_remembered_options() -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    ctx.seams().options.show_remembered();
    true
}

/// `updateFeedbackPlaceholder(text)`, for the browser test. No text asks for the default.
#[wasm_bindgen]
pub fn set_feedback_placeholder(text: Option<String>) -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    ctx.seams().options.placeholder(text.as_deref());
    true
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use leptos::prelude::Set;
    use leptos::reactive::owner::Owner;

    use aiia_types::TaskStatus;

    use super::*;
    use crate::seams::doubles::EchoTranslate;
    use crate::state::Task;

    /// The boxes and attributes that the container and the answer box hold, in memory.
    #[derive(Default)]
    struct Model {
        signature: RefCell<Option<String>>,
        task: RefCell<String>,
        boxes: RefCell<Vec<(String, bool, bool)>>,
        visible: Cell<bool>,
        key: RefCell<Option<String>>,
        placeholder: RefCell<Option<String>>,
    }

    impl OptionsPage for Model {
        fn has_container(&self) -> bool {
            true
        }

        fn rendered_signature(&self) -> Option<String> {
            self.signature.borrow().clone()
        }

        fn rendered_task(&self) -> String {
            self.task.borrow().clone()
        }

        fn box_states(&self) -> Vec<bool> {
            self.boxes.borrow().iter().map(|entry| entry.1).collect()
        }

        fn has_children(&self) -> bool {
            !self.boxes.borrow().is_empty()
        }

        fn mark(&self, signature: &str, task: &str) {
            *self.signature.borrow_mut() = Some(signature.to_owned());
            *self.task.borrow_mut() = task.to_owned();
        }

        fn clear(&self) {
            self.boxes.borrow_mut().clear();
        }

        fn append_box(&self, _index: usize, option: &OptionBox<'_>) {
            self.boxes.borrow_mut().push((
                option.value.to_owned(),
                option.checked,
                option.recommended,
            ));
        }

        fn set_visible(&self, visible: bool) {
            self.visible.set(visible);
        }
    }

    impl PlaceholderPage for Model {
        fn has_answer(&self) -> bool {
            true
        }

        fn clear_i18n_key(&self) {
            *self.key.borrow_mut() = None;
        }

        fn set_i18n_key(&self, key: &str) {
            *self.key.borrow_mut() = Some(key.to_owned());
        }

        fn set_placeholder(&self, text: &str) {
            *self.placeholder.borrow_mut() = Some(text.to_owned());
        }
    }

    fn texts(list: &[&str]) -> Vec<String> {
        list.iter().map(|text| (*text).to_owned()).collect()
    }

    fn task(id: &str, status: TaskStatus) -> Task {
        Task {
            task_id: id.to_owned(),
            status,
            ..Task::default()
        }
    }

    fn with_widget(work: impl FnOnce(AppCtx, &OptionsWidget<Model>)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _handles) = AppCtx::for_tests();
            let widget = OptionsWidget::new(ctx, Model::default());
            work(ctx, &widget);
        });
        owner.cleanup();
    }

    #[test]
    fn the_boxes_follow_the_recommendations_when_nothing_was_saved() {
        with_widget(|ctx, widget| {
            ctx.active.set(Some(TaskId::from("a")));
            widget.show(&texts(&["Yes", "No"]), &[true, false]);
            assert_eq!(
                *widget.page.boxes.borrow(),
                [
                    ("Yes".to_owned(), true, true),
                    ("No".to_owned(), false, false)
                ]
            );
            assert!(widget.page.visible.get());
            assert_eq!(*widget.page.task.borrow(), "a");
        });
    }

    #[test]
    fn the_saved_ticks_of_the_active_task_win_over_the_recommendations() {
        with_widget(|ctx, widget| {
            let id = TaskId::from("a");
            ctx.active.set(Some(id.clone()));
            ctx.with_task_local(&id, |local| local.options_state = Some(vec![false, true]));
            widget.show(&texts(&["Yes", "No"]), &[true, false]);
            let ticks: Vec<bool> = widget
                .page
                .boxes
                .borrow()
                .iter()
                .map(|entry| entry.1)
                .collect();
            assert_eq!(ticks, [false, true]);
        });
    }

    #[test]
    fn a_task_that_has_no_saved_ticks_gets_no_record_from_a_draw() {
        with_widget(|ctx, widget| {
            ctx.active.set(Some(TaskId::from("a")));
            widget.show(&texts(&["Yes"]), &[true]);
            assert_eq!(ctx.per_task.with_value(|records| records.len()), 0);
        });
    }

    #[test]
    fn only_an_open_task_of_the_list_is_remembered() {
        with_widget(|ctx, widget| {
            ctx.tasks.set(vec![
                task("open", TaskStatus::Active),
                task("done", TaskStatus::Completed),
            ]);
            widget.remember(&TaskId::from("open"), &texts(&["A"]), &[true]);
            widget.remember(&TaskId::from("done"), &texts(&["B"]), &[]);
            widget.remember(&TaskId::from("unknown"), &texts(&["C"]), &[]);
            widget.remember(&TaskId::from(""), &texts(&["D"]), &[]);
            let known = widget
                .known_options(&TaskId::from("open"))
                .expect("remembered");
            assert_eq!(known.options, ["A"]);
            assert_eq!(known.defaults, [true]);
            assert_eq!(ctx.per_task.with_value(|records| records.len()), 1);
        });
    }

    #[test]
    fn a_switch_shows_the_remembered_boxes_or_none() {
        with_widget(|ctx, widget| {
            ctx.tasks.set(vec![
                task("a", TaskStatus::Active),
                task("b", TaskStatus::Active),
            ]);
            widget.remember(&TaskId::from("b"), &texts(&["One", "Two"]), &[false, true]);

            ctx.active.set(Some(TaskId::from("a")));
            widget.show_remembered();
            assert!(widget.page.boxes.borrow().is_empty());
            assert_eq!(*widget.page.task.borrow(), "a");

            ctx.active.set(Some(TaskId::from("b")));
            widget.show_remembered();
            let ticks: Vec<bool> = widget
                .page
                .boxes
                .borrow()
                .iter()
                .map(|entry| entry.1)
                .collect();
            assert_eq!(ticks, [false, true]);

            // The boxes on screen are already the active task's: they stay.
            widget.page.boxes.borrow_mut()[0].1 = true;
            widget.show_remembered();
            assert!(widget.page.boxes.borrow()[0].1);
        });
    }

    #[test]
    fn no_active_task_shows_nothing_new() {
        with_widget(|_, widget| {
            widget.show_remembered();
            assert!(widget.page.signature.borrow().is_none());
        });
    }

    #[test]
    fn a_task_placeholder_wins_and_the_default_is_translated() {
        with_widget(|ctx, widget| {
            let echo = Rc::new(EchoTranslate::default());
            echo.texts
                .borrow_mut()
                .insert(PLACEHOLDER_KEY.to_owned(), "Type here".to_owned());
            ctx.update_seams(|seams| seams.translate = echo);

            widget.placeholder(Some("Say why"));
            assert_eq!(widget.page.placeholder.borrow().as_deref(), Some("Say why"));
            assert_eq!(*widget.page.key.borrow(), None);

            widget.placeholder(Some("   "));
            assert_eq!(
                widget.page.placeholder.borrow().as_deref(),
                Some("Type here")
            );
            assert_eq!(widget.page.key.borrow().as_deref(), Some(PLACEHOLDER_KEY));

            widget.placeholder(None);
            assert_eq!(
                widget.page.placeholder.borrow().as_deref(),
                Some("Type here")
            );
        });
    }

    #[test]
    fn the_test_lists_are_read_as_json_or_refused() {
        assert_eq!(list_of_text(r#"["a","b"]"#), Some(texts(&["a", "b"])));
        assert_eq!(list_of_text("[1]"), None);
        assert_eq!(list_of_flags("[true,false]"), Some(vec![true, false]));
        assert_eq!(list_of_flags(r#"["x"]"#), None);
        assert!(!show_options("[]", "[]"), "no page runs on the host");
    }
}
