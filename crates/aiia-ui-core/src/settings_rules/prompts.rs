//! The reply settings: the wording of the loop, the countdown, and the two lists of rows.
//!
//! One reader serves every source of a value, as with the Bark options: a box, the server, and
//! the copy that the page keeps. The rules are those of `prompt_switching.py`. The page holds what
//! the server keeps and sends nothing else. Limits count code points, as Python does.

use serde_json::{Map, Value};

use crate::i18n::Params;
use crate::jscompat::{self, JsValue};

use super::bark::strip;
use super::{Notice, Say};
use crate::image_rules::Level;

pub const RESUBMIT_MODES: [&str; 2] = ["escalate", "rotate"];
pub const RESUBMIT_FOLLOWUPS_MAX: usize = 20;
pub const SUFFIX_PRESETS_MAX: usize = 20;
pub const PROMPT_TEXT_MAX: usize = 100_000;
pub const PRESET_PHASE_MAX: usize = 32;
pub const PRESET_LABEL_MAX: usize = 16;
/// The countdown of an auto reply, in seconds, when the server has none.
pub const DEFAULT_COUNTDOWN: f64 = 240.0;
const COUNTDOWN_MIN: f64 = 10.0;
const COUNTDOWN_MAX: f64 = 3600.0;

/// `_promptCut`: at most `max` code points.
pub fn cut(text: &str, max: usize) -> String {
    // A text that is not longer than the limit in UTF-16 units cannot be longer in code points,
    // so taking `max` code points is the same rule for every text.
    text.chars().take(max).collect()
}

/// `_promptCondition`: a phase or a tab name. White space at both ends goes. Anything but text is
/// empty.
pub fn condition(value: &Value, max: usize) -> String {
    match value {
        Value::String(text) => cut(strip(text), max),
        _ => String::new(),
    }
}

/// `_promptMode`: one of the two modes, spelled in any case and padded. Anything else is the first.
pub fn read_mode(value: &Value) -> &'static str {
    if let Value::String(text) = value {
        let word = jscompat::to_lower_case(strip(text));
        if let Some(mode) = RESUBMIT_MODES.iter().find(|mode| **mode == word) {
            return mode;
        }
    }
    RESUBMIT_MODES[0]
}

/// The sentences of the boxes, read: a blank one goes, the others stay as they are (a sentence
/// may begin with a line break), twenty at most.
pub fn followups_from_boxes<'a>(boxes: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut sentences = Vec::new();
    for item in boxes {
        if strip(item).is_empty() {
            continue;
        }
        sentences.push(cut(item, PROMPT_TEXT_MAX));
        if sentences.len() >= RESUBMIT_FOLLOWUPS_MAX {
            break;
        }
    }
    sentences
}

/// `_promptFollowups`: a text is one sentence, a list is a list of sentences, and its items that
/// are not text are skipped.
pub fn read_followups(value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => followups_from_boxes([text.as_str()]),
        Value::Array(items) => followups_from_boxes(items.iter().filter_map(Value::as_str)),
        _ => Vec::new(),
    }
}

/// One line of the table of suffixes: a phase, the name of its tab and the text to add.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preset {
    pub phase: String,
    pub label: String,
    pub suffix: String,
}

impl Preset {
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("phase".to_owned(), Value::String(self.phase.clone()));
        map.insert("label".to_owned(), Value::String(self.label.clone()));
        map.insert("suffix".to_owned(), Value::String(self.suffix.clone()));
        Value::Object(map)
    }
}

/// A line with no phase, no tab name and no suffix is no line: it would only let an empty row of
/// the editor swallow the default suffix.
fn preset_of(phase: &str, label: &str, suffix: &str) -> Option<Preset> {
    let preset = Preset {
        phase: cut(strip(phase), PRESET_PHASE_MAX),
        label: cut(strip(label), PRESET_LABEL_MAX),
        suffix: cut(suffix, PROMPT_TEXT_MAX),
    };
    (!preset.phase.is_empty() || !preset.label.is_empty() || !preset.suffix.is_empty())
        .then_some(preset)
}

/// The rows of the boxes, read. A row is its phase, its tab name and its suffix.
pub fn presets_from_boxes<'a>(rows: impl IntoIterator<Item = [&'a str; 3]>) -> Vec<Preset> {
    let mut presets = Vec::new();
    for [phase, label, suffix] in rows {
        let Some(preset) = preset_of(phase, label, suffix) else {
            continue;
        };
        presets.push(preset);
        if presets.len() >= SUFFIX_PRESETS_MAX {
            break;
        }
    }
    presets
}

/// `_promptPresets`: an object is one line, a list is a list of lines, and its items that are not
/// objects are skipped.
pub fn read_presets(value: &Value) -> Vec<Preset> {
    // Anything but text is the empty text, which the readers of the three boxes agree on.
    fn text_of<'a>(map: &'a Map<String, Value>, name: &str) -> &'a str {
        match map.get(name) {
            Some(Value::String(text)) => text,
            _ => "",
        }
    }
    fn line(map: &Map<String, Value>) -> [&str; 3] {
        [
            text_of(map, "phase"),
            text_of(map, "label"),
            text_of(map, "suffix"),
        ]
    }
    match value {
        Value::Object(map) => presets_from_boxes([line(map)]),
        Value::Array(items) => {
            presets_from_boxes(items.iter().filter_map(Value::as_object).map(line))
        }
        _ => Vec::new(),
    }
}

/// `_normalizeFeedbackCountdown`: 0 for any value that is not positive, a whole number of seconds
/// between 10 and 3600 for the others, and `None` for an empty value and for one that is no number.
pub fn normalize_countdown(raw: &JsValue) -> Option<u32> {
    let text = match raw {
        JsValue::Undefined | JsValue::Null => String::new(),
        other => other.to_js_string(),
    };
    let text = jscompat::trim(&text);
    if text.is_empty() {
        return None;
    }
    let number = jscompat::string_to_number(text);
    if !number.is_finite() {
        return None;
    }
    if number <= 0.0 {
        return Some(0);
    }
    let seconds = jscompat::math_round(number).clamp(COUNTDOWN_MIN, COUNTDOWN_MAX);
    Some(seconds as u32)
}

/// What the countdown box does when the person leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CountdownBox {
    /// The text is no number: the box shows what the page kept.
    Restore { shown: String },
    /// The value is saved. The box shows what the server keeps, so it is written again when the
    /// text differs.
    Save { value: u32, rewrite: Option<String> },
}

/// The countdown box was left. `kept` is the countdown of the page, if it has one.
pub fn countdown_box(text: &str, kept: Option<f64>) -> CountdownBox {
    match normalize_countdown(&JsValue::from(text)) {
        None => CountdownBox::Restore {
            shown: jscompat::number_to_string(kept.unwrap_or(DEFAULT_COUNTDOWN)),
        },
        Some(value) => {
            let shown = value.to_string();
            CountdownBox::Save {
                value,
                rewrite: (text != shown).then_some(shown),
            }
        }
    }
}

/// The mode box was changed. The box shows the mode that the server keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeBox {
    pub value: &'static str,
    pub rewrite: bool,
}

pub fn mode_box(text: &str) -> ModeBox {
    let value = read_mode(&Value::String(text.to_owned()));
    ModeBox {
        value,
        rewrite: text != value,
    }
}

/// A change to the reply settings that the page sends.
#[derive(Debug, Clone, PartialEq)]
pub enum FeedbackUpdate {
    Countdown(u32),
    ResubmitPrompt(String),
    PromptSuffix(String),
    Mode(&'static str),
    Followups(Vec<String>),
    Presets(Vec<Preset>),
}

impl FeedbackUpdate {
    /// The name on the server and the value to send.
    pub fn entry(&self) -> (&'static str, Value) {
        match self {
            FeedbackUpdate::Countdown(seconds) => ("frontend_countdown", Value::from(*seconds)),
            FeedbackUpdate::ResubmitPrompt(text) => {
                ("resubmit_prompt", Value::String(text.clone()))
            }
            FeedbackUpdate::PromptSuffix(text) => ("prompt_suffix", Value::String(text.clone())),
            FeedbackUpdate::Mode(mode) => ("resubmit_mode", Value::String((*mode).to_owned())),
            FeedbackUpdate::Followups(items) => (
                "resubmit_followups",
                Value::Array(items.iter().cloned().map(Value::String).collect()),
            ),
            FeedbackUpdate::Presets(items) => (
                "prompt_suffix_presets",
                Value::Array(items.iter().map(Preset::to_json).collect()),
            ),
        }
    }

    /// The update as a body of one entry.
    pub fn to_json(&self) -> Map<String, Value> {
        let (key, value) = self.entry();
        let mut map = Map::new();
        map.insert(key.to_owned(), value);
        map
    }
}

/// The reply settings as the page holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedbackConfig {
    pub frontend_countdown: f64,
    pub resubmit_prompt: String,
    pub prompt_suffix: String,
    pub resubmit_followups: Vec<String>,
    pub resubmit_mode: &'static str,
    pub prompt_suffix_presets: Vec<Preset>,
}

impl Default for FeedbackConfig {
    fn default() -> Self {
        FeedbackConfig {
            frontend_countdown: DEFAULT_COUNTDOWN,
            resubmit_prompt: String::new(),
            prompt_suffix: String::new(),
            resubmit_followups: Vec::new(),
            resubmit_mode: RESUBMIT_MODES[0],
            prompt_suffix_presets: Vec::new(),
        }
    }
}

impl FeedbackConfig {
    /// Take one entry of a body, with the reader of its name. A value of the wrong type is the
    /// default, as with the notification settings. A name that is not known is ignored.
    pub fn set_entry(&mut self, key: &str, value: &Value) {
        let text = |value: &Value| match value {
            Value::String(text) => text.clone(),
            _ => String::new(),
        };
        match key {
            "frontend_countdown" => {
                self.frontend_countdown = match value {
                    Value::Number(number) => number.as_f64().unwrap_or(DEFAULT_COUNTDOWN),
                    _ => DEFAULT_COUNTDOWN,
                };
            }
            "resubmit_prompt" => self.resubmit_prompt = text(value),
            "prompt_suffix" => self.prompt_suffix = text(value),
            "resubmit_followups" => self.resubmit_followups = read_followups(value),
            "resubmit_mode" => self.resubmit_mode = read_mode(value),
            "prompt_suffix_presets" => self.prompt_suffix_presets = read_presets(value),
            _ => {}
        }
    }

    /// `Object.assign(config, updates)`: every entry of the body replaces its value.
    pub fn merge(&mut self, updates: &Map<String, Value>) {
        for (key, value) in updates {
            self.set_entry(key, value);
        }
    }

    /// The settings that the server gave, with every missing value the default.
    pub fn from_map(map: &Map<String, Value>) -> FeedbackConfig {
        let mut config = FeedbackConfig::default();
        config.merge(map);
        config
    }

    /// The settings as a body, the six names in the order of the page.
    pub fn to_json(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert(
            "frontend_countdown".to_owned(),
            super::js_number(self.frontend_countdown),
        );
        map.insert(
            "resubmit_prompt".to_owned(),
            Value::String(self.resubmit_prompt.clone()),
        );
        map.insert(
            "prompt_suffix".to_owned(),
            Value::String(self.prompt_suffix.clone()),
        );
        map.insert(
            "resubmit_followups".to_owned(),
            FeedbackUpdate::Followups(self.resubmit_followups.clone())
                .entry()
                .1,
        );
        map.insert(
            "resubmit_mode".to_owned(),
            Value::String(self.resubmit_mode.to_owned()),
        );
        map.insert(
            "prompt_suffix_presets".to_owned(),
            FeedbackUpdate::Presets(self.prompt_suffix_presets.clone())
                .entry()
                .1,
        );
        map
    }
}

/// `loadFeedbackConfig`: the answer of the server, or the defaults when it has none to give.
pub fn load_feedback(response_ok: bool, body: Option<&Value>) -> FeedbackConfig {
    if response_ok
        && let Some(Value::Object(map)) = body
        && map.get("status") == Some(&Value::String("success".to_owned()))
        && let Some(Value::Object(config)) = map.get("config")
    {
        return FeedbackConfig::from_map(config);
    }
    FeedbackConfig::default()
}

/// The text of `data.message` when it is truthy, which is what the page shows in place of its own
/// words. The page sets it as text, so a number shows as its digits.
fn server_message(map: &Map<String, Value>) -> Option<String> {
    let value = JsValue::from(map.get("message")?);
    value.is_truthy().then(|| value.to_js_string())
}

fn failed_or(map: &Map<String, Value>, key: &'static str) -> Notice {
    match server_message(map) {
        Some(text) => Notice::text(text, Level::Error),
        None => Notice::key(key, Level::Error),
    }
}

/// What the server said to a save of reply settings.
#[derive(Debug, Clone, PartialEq)]
pub enum FeedbackSave {
    /// The server took the change. `persisted` is false when it could not write the file.
    Saved { persisted: bool },
    /// The server refused it, or no answer came: this is what the page says.
    Refused(Notice),
}

/// `_postFeedbackConfigUpdates`. `body` is `None` when the answer had no JSON in it, which the
/// page reads as an empty object, and `Some(Null)` when it was `null`, which it fails on.
pub fn feedback_save_outcome(response_ok: bool, body: Option<&Value>) -> FeedbackSave {
    const FAILED: &str = "settings.feedbackConfigSaveFailed";
    match body {
        Some(Value::Object(map)) => {
            if response_ok && map.get("status") == Some(&Value::String("success".to_owned())) {
                FeedbackSave::Saved {
                    persisted: map.get("persisted") != Some(&Value::Bool(false)),
                }
            } else {
                FeedbackSave::Refused(failed_or(map, FAILED))
            }
        }
        _ => FeedbackSave::Refused(Notice::key(FAILED, Level::Error)),
    }
}

/// `_showFeedbackConfigSaveResult`.
pub fn feedback_save_notice(save: &FeedbackSave) -> Notice {
    match save {
        // Taken by the server, not written to the file: not "saved".
        FeedbackSave::Saved { persisted: false } => {
            Notice::key("settings.configNotPersisted", Level::Error)
        }
        FeedbackSave::Saved { persisted: true } => {
            Notice::key("settings.feedbackConfigSaved", Level::Success)
        }
        FeedbackSave::Refused(notice) => notice.clone(),
    }
}

/// What the page does with the defaults that a reset brings.
#[derive(Debug, Clone, PartialEq)]
pub enum ResetDefaults<'a> {
    /// Take these entries into the settings.
    Keys(&'a Map<String, Value>),
    /// The server sent a list in place of the defaults. Its entries are no names, so none is taken.
    Nothing,
    /// The server sent no defaults: ask it for the settings again.
    Reload,
}

/// What the server said to a reset of the reply settings.
#[derive(Debug, Clone, PartialEq)]
pub enum FeedbackReset<'a> {
    Failed(Notice),
    Done {
        defaults: ResetDefaults<'a>,
        persisted: bool,
    },
}

impl FeedbackReset<'_> {
    /// The line that the page shows when the reset is over.
    pub fn notice(&self) -> Notice {
        match self {
            FeedbackReset::Failed(notice) => notice.clone(),
            FeedbackReset::Done {
                persisted: false, ..
            } => Notice::key("settings.configNotPersisted", Level::Error),
            FeedbackReset::Done { .. } => {
                Notice::key("settings.feedbackConfigReset", Level::Success)
            }
        }
    }
}

/// `resetFeedbackConfig`, from the answer on. The questions before it (the confirmation and the
/// save that is still waiting) belong to the page.
pub fn feedback_reset_outcome(response_ok: bool, body: Option<&Value>) -> FeedbackReset<'_> {
    let failed = || {
        FeedbackReset::Failed(Notice::key(
            "settings.feedbackConfigResetFailed",
            Level::Error,
        ))
    };
    let Some(Value::Object(map)) = body else {
        return failed();
    };
    if !response_ok || map.get("status") != Some(&Value::String("success".to_owned())) {
        return FeedbackReset::Failed(failed_or(map, "settings.feedbackConfigResetFailed"));
    }
    let defaults = match map.get("defaults") {
        Some(Value::Object(keys)) => ResetDefaults::Keys(keys),
        Some(Value::Array(_)) => ResetDefaults::Nothing,
        _ => ResetDefaults::Reload,
    };
    FeedbackReset::Done {
        defaults,
        persisted: map.get("persisted") != Some(&Value::Bool(false)),
    }
}

// --- the two lists of rows

/// The two lists of the settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    /// The sentences from the second auto reply on.
    Followups,
    /// The table of suffixes by phase.
    Presets,
}

/// The elements of the fold of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptIds {
    pub list: &'static str,
    pub empty: &'static str,
    pub add: &'static str,
    pub count: &'static str,
    pub badge: &'static str,
}

impl PromptKind {
    pub const ALL: [PromptKind; 2] = [PromptKind::Followups, PromptKind::Presets];

    /// The name on the page: `followups` or `presets`.
    pub fn name(self) -> &'static str {
        match self {
            PromptKind::Followups => "followups",
            PromptKind::Presets => "presets",
        }
    }

    pub fn from_name(name: &str) -> Option<PromptKind> {
        PromptKind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The name on the server.
    pub fn key(self) -> &'static str {
        match self {
            PromptKind::Followups => "resubmit_followups",
            PromptKind::Presets => "prompt_suffix_presets",
        }
    }

    /// How many rows the server keeps.
    pub fn max(self) -> usize {
        match self {
            PromptKind::Followups => RESUBMIT_FOLLOWUPS_MAX,
            PromptKind::Presets => SUFFIX_PRESETS_MAX,
        }
    }

    /// The number the first row has in its title. The resubmit prompt is round 1, so the first
    /// sentence is round 2.
    pub fn first(self) -> usize {
        match self {
            PromptKind::Followups => 2,
            PromptKind::Presets => 1,
        }
    }

    pub fn ids(self) -> PromptIds {
        match self {
            PromptKind::Followups => PromptIds {
                list: "resubmit-followups-list",
                empty: "resubmit-followups-empty",
                add: "resubmit-followups-add",
                count: "resubmit-followups-count",
                badge: "resubmit-followups-badge",
            },
            PromptKind::Presets => PromptIds {
                list: "suffix-presets-list",
                empty: "suffix-presets-empty",
                add: "suffix-presets-add",
                count: "suffix-presets-count",
                badge: "suffix-presets-badge",
            },
        }
    }
}

/// The title of a row and the labels of its three buttons, with the number of the row in them.
#[derive(Debug, Clone, PartialEq)]
pub struct RowTexts {
    pub title: Say,
    pub up: Say,
    pub down: Say,
    pub remove: Say,
}

fn numbered(key: &'static str, number: usize) -> Say {
    let mut params = Params::new();
    params.insert("number".to_owned(), JsValue::from(number));
    Say::Key { key, params }
}

impl PromptKind {
    /// `_promptRowTexts`.
    pub fn row_texts(self, number: usize) -> RowTexts {
        let (title, up, down, remove) = match self {
            PromptKind::Followups => (
                "settings.followupRound",
                "settings.followupMoveUp",
                "settings.followupMoveDown",
                "settings.followupRemove",
            ),
            PromptKind::Presets => (
                "settings.presetLine",
                "settings.presetMoveUp",
                "settings.presetMoveDown",
                "settings.presetRemove",
            ),
        };
        RowTexts {
            title: numbered(title, number),
            up: numbered(up, number),
            down: numbered(down, number),
            remove: numbered(remove, number),
        }
    }

    /// Whether the list has room for a row. A new row is empty and changes nothing that is saved.
    /// The person is put in its first box, which is [`Focus::FirstBox`] of the old length.
    pub fn can_add(self, rows: usize) -> bool {
        rows < self.max()
    }
}

/// The buttons of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    Up,
    Down,
    Remove,
}

impl RowAction {
    pub const ALL: [RowAction; 3] = [RowAction::Up, RowAction::Down, RowAction::Remove];

    /// The value of `data-action`.
    pub fn name(self) -> &'static str {
        match self {
            RowAction::Up => "up",
            RowAction::Down => "down",
            RowAction::Remove => "remove",
        }
    }

    pub fn from_name(name: &str) -> Option<RowAction> {
        RowAction::ALL
            .into_iter()
            .find(|action| action.name() == name)
    }
}

/// Where the focus goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The add button of the list.
    Add,
    /// The first box of the row at this place, counted after the change.
    FirstBox(usize),
    /// A button of the row at this place. The move of a node drops its focus in some browsers, so
    /// the button is focused again.
    Button { row: usize, action: RowAction },
}

/// What a button did to the order of the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Remove { index: usize },
    Move { from: usize, to: usize },
}

/// What the page does after a button of a row was pressed: the change, then the saving of the list,
/// then the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Acted {
    pub order: Order,
    pub focus: Focus,
}

/// `_actOnPromptRow`. `rows` is the length of the list and `index` the place of the row. A move
/// button at the end of the list stays in the tab order (`aria-disabled`, not `disabled`) so that
/// focus is not lost when the row reaches the end. It does nothing, which is `None`.
pub fn act(rows: usize, index: usize, action: RowAction) -> Option<Acted> {
    if index >= rows {
        return None;
    }
    match action {
        RowAction::Remove => {
            let rest = rows - 1;
            let focus = if rest == 0 {
                Focus::Add
            } else {
                Focus::FirstBox(index.min(rest - 1))
            };
            Some(Acted {
                order: Order::Remove { index },
                focus,
            })
        }
        RowAction::Up | RowAction::Down => {
            let to = if action == RowAction::Up {
                index.checked_sub(1)?
            } else {
                index + 1
            };
            if to >= rows {
                return None;
            }
            Some(Acted {
                order: Order::Move { from: index, to },
                focus: Focus::Button { row: to, action },
            })
        }
    }
}

/// What the page shows of a row: its texts, and whether a move button is at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    pub texts: RowTexts,
    pub up_disabled: bool,
    pub down_disabled: bool,
}

/// What the page shows of a list, from the number of its rows.
#[derive(Debug, Clone, PartialEq)]
pub struct ListView {
    pub rows: Vec<RowView>,
    pub count: Say,
    pub empty_hidden: bool,
    pub add_disabled: bool,
    pub badge: String,
    pub badge_hidden: bool,
}

/// `_syncPromptList`, for the part that is a rule: the numbers in the titles, the buttons at the
/// edges, the count, the note of an empty list and the add button.
pub fn list_view(kind: PromptKind, rows: usize) -> ListView {
    let views = (0..rows)
        .map(|index| RowView {
            texts: kind.row_texts(index + kind.first()),
            up_disabled: index == 0,
            down_disabled: index + 1 == rows,
        })
        .collect();
    let mut params = Params::new();
    params.insert("count".to_owned(), JsValue::from(rows));
    params.insert("max".to_owned(), JsValue::from(kind.max()));
    ListView {
        rows: views,
        count: Say::Key {
            key: "settings.promptListCount",
            params,
        },
        empty_hidden: rows > 0,
        add_disabled: rows >= kind.max(),
        badge: rows.to_string(),
        badge_hidden: rows == 0,
    }
}

/// The phase box or the tab box of a preset row was left (`max` is the limit of the box). The box
/// shows what the server keeps, so the spaces at both ends go. The answer is the text to write
/// into the box, or `None` when the box already shows it. The list is saved either way.
pub fn leave_condition_box(text: &str, max: usize) -> Option<String> {
    let kept = condition(&Value::String(text.to_owned()), max);
    (kept != text).then_some(kept)
}
