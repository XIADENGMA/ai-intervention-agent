//! Typed handles to the elements of the HTML shell.
//!
//! `Els::bind()` looks up every id that the page needs, once, at boot. It does not stop at the
//! first miss: the error lists every id that is absent and every id whose element has another type
//! than the code expects, so one run shows the whole gap between the template and the page.
//!
//! The table is the contract with `templates/web_ui.html`. A test compares it with the ids that
//! the Python baseline serves (`contract/vectors/ui_shell_ids.json`).
//!
//! Elements that the script creates at run time are not here, because they do not exist at boot:
//! `_aiia-toast`, `new-task-hint`, `countdown-<task id>` and `preview-<image id>`. The optional
//! `aiia-config` script tag is not in the template either. `NOT_BOUND` lists the ids of the shell
//! that no script reads.

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    Document, Element, HtmlButtonElement, HtmlElement, HtmlImageElement, HtmlInputElement,
    HtmlSelectElement, HtmlTextAreaElement,
};

use crate::dom;

/// An id of the shell and the type of element that the page expects behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound {
    pub id: &'static str,
    pub kind: &'static str,
}

/// Ids of the shell that have no handle, each with the reason.
pub const NOT_BOUND: &[(&str, &str)] = &[
    (
        "masterBg",
        "SVG gradient of the logo, painted through `url(#masterBg)`; no script reads it",
    ),
    (
        "aiFluidCore",
        "SVG gradient of the logo, painted through `url(#aiFluidCore)`; no script reads it",
    ),
    (
        "interventionControl",
        "SVG gradient of the logo, painted through `url(#interventionControl)`; no script reads it",
    ),
    (
        "aiShape",
        "SVG path of the logo, drawn by the SVG itself; no script reads it",
    ),
    (
        "content-skeleton",
        "loading skeleton inside `#description`; the first translation pass replaces it with the text of `page.loading`, in the old page too; no script reads it",
    ),
];

/// An id whose element is not the kind of element that the page expects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrongType {
    pub id: &'static str,
    pub expected: &'static str,
    /// The tag name that the browser found, in lower case.
    pub found: String,
}

/// Everything that `Els::bind()` could not bind.
#[derive(Debug, Clone, PartialEq, Eq, Default, thiserror::Error)]
#[error("{}", self.summary())]
pub struct BindError {
    pub no_document: bool,
    pub missing: Vec<&'static str>,
    pub wrong_type: Vec<WrongType>,
}

impl BindError {
    /// One line per kind of problem, for the error screen and the console.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.no_document {
            lines.push("The page has no document.".to_owned());
        }
        if !self.missing.is_empty() {
            lines.push(format!(
                "{} required {} missing: {}",
                self.missing.len(),
                if self.missing.len() == 1 {
                    "id is"
                } else {
                    "ids are"
                },
                self.missing.join(", ")
            ));
        }
        for wrong in &self.wrong_type {
            lines.push(format!(
                "`{}` should be {} and is <{}>",
                wrong.id, wrong.expected, wrong.found
            ));
        }
        lines
    }

    fn summary(&self) -> String {
        self.lines().join("; ")
    }
}

/// One id of the table with the check for the type behind it. The check is the `instanceof` that
/// `dyn_into` runs, kept as a function pointer so that one loop walks all the rows.
struct Row {
    bound: Bound,
    is_instance: fn(&JsValue) -> bool,
}

fn lookup(document: &Document, row: &Row, problems: &mut BindError) -> Option<Element> {
    let id = row.bound.id;
    let Some(element) = document.get_element_by_id(id) else {
        problems.missing.push(id);
        return None;
    };
    if (row.is_instance)(element.as_ref()) {
        return Some(element);
    }
    problems.wrong_type.push(WrongType {
        id,
        expected: row.bound.kind,
        found: element.tag_name().to_lowercase(),
    });
    None
}

/// Look up every row before the result is decided, so that the error holds all the problems at
/// once. The elements come back in the order of `rows`.
fn bind_rows(document: &Document, rows: &[Row]) -> Result<Vec<Element>, BindError> {
    let mut problems = BindError::default();
    let mut found = Vec::with_capacity(rows.len());
    for row in rows {
        found.extend(lookup(document, row, &mut problems));
    }
    if problems.missing.is_empty() && problems.wrong_type.is_empty() {
        Ok(found)
    } else {
        Err(problems)
    }
}

/// The next element as the type of the field that it fills. `bind_rows` checked each element
/// against the type of its row. The rows and the fields come from one list, so the elements are
/// as many as the fields.
///
/// It stays a call. Inlined into the 145 fields of `Els`, it was the biggest function of the
/// page.
#[inline(never)]
fn take<T: JsCast>(elements: &mut std::vec::IntoIter<Element>) -> T {
    elements
        .next()
        .expect("the table has one row for each field")
        .unchecked_into()
}

macro_rules! els {
    ($($field:ident: $ty:ident = $id:literal,)*) => {
        /// Handles to the elements of the shell, one per id of the table.
        #[derive(Debug, Clone)]
        pub struct Els {
            $(pub $field: $ty,)*
        }

        /// Every id that `Els` binds, in the order of the template, with the type it expects.
        pub const BOUND: &[Bound] = &[
            $(Bound { id: $id, kind: stringify!($ty) },)*
        ];

        const ROWS: &[Row] = &[
            $(Row {
                bound: Bound { id: $id, kind: stringify!($ty) },
                is_instance: <$ty as JsCast>::instanceof,
            },)*
        ];

        impl Els {
            /// Bind the handles in the page's document.
            pub fn bind() -> Result<Self, BindError> {
                match dom::document() {
                    Ok(document) => Self::bind_in(&document),
                    Err(_) => Err(BindError { no_document: true, ..BindError::default() }),
                }
            }

            /// Bind the handles in `document`. Every lookup runs before the result is decided, so
            /// the error holds all the problems at once.
            pub fn bind_in(document: &Document) -> Result<Self, BindError> {
                let mut elements = bind_rows(document, ROWS)?.into_iter();
                Ok(Self {
                    $($field: take(&mut elements),)*
                })
            }
        }
    };
}

els! {
    sse_status_indicator: HtmlElement = "sse-status-indicator",
    theme_toggle_btn: HtmlButtonElement = "theme-toggle-btn",
    settings_btn: HtmlButtonElement = "settings-btn",
    task_tabs_container: HtmlElement = "task-tabs-container",
    task_tabs: HtmlElement = "task-tabs",
    aiia_tri_state_panel: HtmlElement = "aiia-tri-state-panel",
    no_content_container: HtmlElement = "no-content-container",
    hourglass_lottie: HtmlElement = "hourglass-lottie",
    no_content_buttons: HtmlElement = "no-content-buttons",
    close_btn: HtmlButtonElement = "close-btn",
    no_content_status_message: HtmlElement = "no-content-status-message",
    content_container: HtmlElement = "content-container",
    description: HtmlElement = "description",
    options_dock: HtmlElement = "options-dock",
    options_container: HtmlElement = "options-container",
    options_resize_handle: HtmlElement = "options-resize-handle",
    options_pin_btn: HtmlButtonElement = "options-pin-btn",
    separator: HtmlElement = "separator",
    image_preview_container: HtmlElement = "image-preview-container",
    image_count: HtmlElement = "image-count",
    clear_all_images_btn: HtmlButtonElement = "clear-all-images-btn",
    image_previews: HtmlElement = "image-previews",
    drag_overlay: HtmlElement = "drag-overlay",
    image_modal: HtmlElement = "image-modal",
    modal_image: HtmlImageElement = "modal-image",
    modal_info: HtmlElement = "modal-info",
    code_paste_panel: HtmlElement = "code-paste-panel",
    code_paste_title: HtmlElement = "code-paste-title",
    code_paste_close_btn: HtmlButtonElement = "code-paste-close-btn",
    code_paste_hint: HtmlElement = "code-paste-hint",
    code_paste_textarea: HtmlTextAreaElement = "code-paste-textarea",
    code_paste_cancel_btn: HtmlButtonElement = "code-paste-cancel-btn",
    code_paste_insert_btn: HtmlButtonElement = "code-paste-insert-btn",
    file_upload_input: HtmlInputElement = "file-upload-input",
    unsent_text_bar: HtmlElement = "unsent-text-bar",
    unsent_text_preview: HtmlElement = "unsent-text-preview",
    unsent_text_restore_btn: HtmlButtonElement = "unsent-text-restore-btn",
    unsent_text_dismiss_btn: HtmlButtonElement = "unsent-text-dismiss-btn",
    feedback_text: HtmlTextAreaElement = "feedback-text",
    feedback_char_counter: HtmlElement = "feedback-char-counter",
    insert_code_btn: HtmlButtonElement = "insert-code-btn",
    upload_image_btn: HtmlButtonElement = "upload-image-btn",
    submit_btn: HtmlButtonElement = "submit-btn",
    status_message: HtmlElement = "status-message",
    settings_panel: HtmlElement = "settings-panel",
    settings_title: HtmlElement = "settings-title",
    settings_close_btn: HtmlButtonElement = "settings-close-btn",
    notification_enabled: HtmlInputElement = "notification-enabled",
    web_notification_enabled: HtmlInputElement = "web-notification-enabled",
    auto_request_permission: HtmlInputElement = "auto-request-permission",
    test_notification_btn: HtmlButtonElement = "test-notification-btn",
    sound_notification_enabled: HtmlInputElement = "sound-notification-enabled",
    sound_mute: HtmlInputElement = "sound-mute",
    sound_volume: HtmlInputElement = "sound-volume",
    custom_sound_status: HtmlElement = "custom-sound-status",
    custom_sound_input: HtmlInputElement = "custom-sound-input",
    custom_sound_test: HtmlButtonElement = "custom-sound-test",
    custom_sound_clear: HtmlButtonElement = "custom-sound-clear",
    mobile_vibrate: HtmlInputElement = "mobile-vibrate",
    bark_notification_enabled: HtmlInputElement = "bark-notification-enabled",
    bark_settings_fields: HtmlElement = "bark-settings-fields",
    bark_device_key_label: HtmlElement = "bark-device-key-label",
    bark_device_key: HtmlInputElement = "bark-device-key",
    bark_device_key_toggle: HtmlButtonElement = "bark-device-key-toggle",
    bark_device_key_hint: HtmlElement = "bark-device-key-hint",
    bark_options: HtmlElement = "bark-options",
    bark_url: HtmlInputElement = "bark-url",
    bark_icon: HtmlInputElement = "bark-icon",
    bark_action: HtmlSelectElement = "bark-action",
    bark_link_fields: HtmlElement = "bark-link-fields",
    bark_url_template: HtmlInputElement = "bark-url-template",
    bark_base_url_status_item: HtmlElement = "bark-base-url-status-item",
    bark_base_url_status_message: HtmlElement = "bark-base-url-status-message",
    bark_base_url_status_suggestion: HtmlElement = "bark-base-url-status-suggestion",
    bark_base_url_copy_btn: HtmlButtonElement = "bark-base-url-copy-btn",
    bark_base_url_recheck_btn: HtmlButtonElement = "bark-base-url-recheck-btn",
    bark_level: HtmlSelectElement = "bark-level",
    bark_level_hint: HtmlElement = "bark-level-hint",
    bark_volume_item: HtmlElement = "bark-volume-item",
    bark_volume: HtmlInputElement = "bark-volume",
    bark_volume_hint: HtmlElement = "bark-volume-hint",
    bark_sound: HtmlInputElement = "bark-sound",
    bark_sound_hint: HtmlElement = "bark-sound-hint",
    bark_call: HtmlInputElement = "bark-call",
    bark_call_hint: HtmlElement = "bark-call-hint",
    bark_subtitle: HtmlInputElement = "bark-subtitle",
    bark_subtitle_hint: HtmlElement = "bark-subtitle-hint",
    bark_group: HtmlInputElement = "bark-group",
    bark_group_hint: HtmlElement = "bark-group-hint",
    bark_image: HtmlInputElement = "bark-image",
    bark_image_hint: HtmlElement = "bark-image-hint",
    bark_markdown: HtmlInputElement = "bark-markdown",
    bark_markdown_hint: HtmlElement = "bark-markdown-hint",
    bark_is_archive: HtmlSelectElement = "bark-is-archive",
    bark_is_archive_hint: HtmlElement = "bark-is-archive-hint",
    bark_ttl: HtmlInputElement = "bark-ttl",
    bark_ttl_hint: HtmlElement = "bark-ttl-hint",
    bark_retract: HtmlInputElement = "bark-retract",
    bark_retract_hint: HtmlElement = "bark-retract-hint",
    test_bark_notification_btn: HtmlButtonElement = "test-bark-notification-btn",
    notify_check_fold: HtmlElement = "notify-check-fold",
    browser_support_status: HtmlElement = "browser-support-status",
    notification_secure_context_status: HtmlElement = "notification-secure-context-status",
    notification_permission_status: HtmlElement = "notification-permission-status",
    audio_status: HtmlElement = "audio-status",
    reset_settings_btn: HtmlButtonElement = "reset-settings-btn",
    feedback_submit_mode_select: HtmlSelectElement = "feedback-submit-mode-select",
    feedback_countdown: HtmlInputElement = "feedback-countdown",
    feedback_resubmit_prompt: HtmlTextAreaElement = "feedback-resubmit-prompt",
    resubmit_followups_fold: HtmlElement = "resubmit-followups-fold",
    resubmit_followups_badge: HtmlElement = "resubmit-followups-badge",
    resubmit_followups_intro: HtmlElement = "resubmit-followups-intro",
    feedback_resubmit_mode: HtmlSelectElement = "feedback-resubmit-mode",
    feedback_resubmit_mode_hint: HtmlElement = "feedback-resubmit-mode-hint",
    resubmit_followups_list: HtmlElement = "resubmit-followups-list",
    resubmit_followups_empty: HtmlElement = "resubmit-followups-empty",
    resubmit_followups_add: HtmlButtonElement = "resubmit-followups-add",
    resubmit_followups_count: HtmlElement = "resubmit-followups-count",
    feedback_prompt_suffix: HtmlTextAreaElement = "feedback-prompt-suffix",
    suffix_presets_fold: HtmlElement = "suffix-presets-fold",
    suffix_presets_badge: HtmlElement = "suffix-presets-badge",
    suffix_presets_intro: HtmlElement = "suffix-presets-intro",
    suffix_presets_list: HtmlElement = "suffix-presets-list",
    suffix_presets_empty: HtmlElement = "suffix-presets-empty",
    suffix_presets_add: HtmlButtonElement = "suffix-presets-add",
    suffix_presets_count: HtmlElement = "suffix-presets-count",
    reset_feedback_config_btn: HtmlButtonElement = "reset-feedback-config-btn",
    language_select: HtmlSelectElement = "language-select",
    config_file_path: HtmlInputElement = "config-file-path",
    open_config_file_btn: HtmlButtonElement = "open-config-file-btn",
    open_config_file_status: HtmlElement = "open-config-file-status",
    shortcuts_fold: HtmlElement = "shortcuts-fold",
    shortcut_submit: HtmlElement = "shortcut-submit",
    shortcut_code: HtmlElement = "shortcut-code",
    shortcut_paste: HtmlElement = "shortcut-paste",
    shortcut_upload: HtmlElement = "shortcut-upload",
    shortcut_delete: HtmlElement = "shortcut-delete",
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use aiia_contract::vectors::load;

    use super::*;

    const SPECIFIC_TAGS: [&str; 5] = ["button", "input", "select", "textarea", "img"];

    fn tag_of(kind: &str) -> Option<&'static str> {
        match kind {
            "HtmlButtonElement" => Some("button"),
            "HtmlInputElement" => Some("input"),
            "HtmlSelectElement" => Some("select"),
            "HtmlTextAreaElement" => Some("textarea"),
            "HtmlImageElement" => Some("img"),
            _ => None,
        }
    }

    #[test]
    fn no_id_is_in_the_table_twice() {
        let ids: BTreeSet<&str> = BOUND.iter().map(|bound| bound.id).collect();
        assert_eq!(ids.len(), BOUND.len());
    }

    #[test]
    fn the_table_matches_the_ids_that_the_baseline_serves() {
        let vectors = load("ui_shell_ids").unwrap();
        for state in vectors["states"].as_array().unwrap() {
            let name = state["state"].as_str().unwrap();
            let served: BTreeMap<&str, &str> = state["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| (row["id"].as_str().unwrap(), row["tag"].as_str().unwrap()))
                .collect();
            let served_ids: BTreeSet<&str> = served.keys().copied().collect();
            let ours: BTreeSet<&str> = BOUND
                .iter()
                .map(|bound| bound.id)
                .chain(NOT_BOUND.iter().map(|(id, _)| *id))
                .collect();
            let lacks: Vec<_> = ours.difference(&served_ids).collect();
            let extra: Vec<_> = served_ids.difference(&ours).collect();
            assert!(
                lacks.is_empty(),
                "ids in the table that the shell lacks ({name}): {lacks:?}"
            );
            assert!(
                extra.is_empty(),
                "ids in the shell that the table lacks ({name}): {extra:?}"
            );

            for bound in BOUND {
                let tag = served[bound.id];
                match tag_of(bound.kind) {
                    Some(want) => assert_eq!(
                        tag, want,
                        "`{}` is <{tag}>, the table says {}",
                        bound.id, bound.kind
                    ),
                    None => assert!(
                        !SPECIFIC_TAGS.contains(&tag),
                        "`{}` is <{tag}>, so the table should name its own type and not {}",
                        bound.id,
                        bound.kind
                    ),
                }
            }
        }
    }

    #[test]
    fn an_id_without_a_handle_is_in_the_shell_and_has_a_reason() {
        let vectors = load("ui_shell_ids").unwrap();
        let first = vectors["states"][0]["ids"].as_array().unwrap();
        for (id, reason) in NOT_BOUND {
            let tag = first
                .iter()
                .find(|row| row["id"] == *id)
                .and_then(|row| row["tag"].as_str())
                .unwrap();
            // The parts of the logo, and the skeleton that the first translation replaces.
            assert!(
                ["lineargradient", "radialgradient", "path", "div"].contains(&tag),
                "{id}: <{tag}>"
            );
            assert!(reason.len() > 20, "{id}: say why");
        }
    }

    #[test]
    fn the_error_names_every_problem_it_found() {
        let error = BindError {
            no_document: false,
            missing: vec!["a-b", "c"],
            wrong_type: vec![WrongType {
                id: "d",
                expected: "HtmlButtonElement",
                found: "div".to_owned(),
            }],
        };
        assert_eq!(
            error.lines(),
            [
                "2 required ids are missing: a-b, c",
                "`d` should be HtmlButtonElement and is <div>"
            ]
        );
        assert_eq!(
            error.to_string(),
            "2 required ids are missing: a-b, c; `d` should be HtmlButtonElement and is <div>"
        );
    }

    #[test]
    fn one_missing_id_reads_in_the_singular() {
        let error = BindError {
            missing: vec!["x"],
            ..BindError::default()
        };
        assert_eq!(error.lines(), ["1 required id is missing: x"]);
    }
}
