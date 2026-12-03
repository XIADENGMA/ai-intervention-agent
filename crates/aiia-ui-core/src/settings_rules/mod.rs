//! The rules of the settings of the page.
//!
//! The old page keeps them in `settings-manager.js`. The notification settings are one object:
//! its defaults, how it is read from the server or from the copy in the browser, which of its
//! values the boxes change, what is sent to the server and what is kept in `localStorage`. The
//! reply settings are a second object with the lists of sentences and the countdown. Nothing here
//! calls the browser. The page owns `fetch`, `localStorage`, the elements and the status line, and
//! a rule that needs one of them takes its answer as a value.
//!
//! * [`bark`] reads the options of a Bark push. The same reader serves a box, the server and the
//!   saved copy, and it keeps out what the server would refuse.
//! * [`Settings`] is the object itself. [`Settings::load`] chooses between the server and the
//!   saved copy, [`Settings::backend_body`] is what is sent, [`change_for_input`] is what a box
//!   changes, and [`Settings::bark_test`] is the check before a test push.
//! * The readers of the reply settings, the countdown rule, the answers of the server about them
//!   and the rules of the two lists of rows are in [`FeedbackConfig`], [`PromptKind`], [`act`]
//!   and their neighbours.
//! * [`status`] words the four rows of the environment block. [`dialog`] holds the small rules of
//!   the panel itself: the keys it takes, where Tab goes and how a template text is filled.
//!
//! A typed [`Settings`] cannot hold a value of the wrong type. The old object could: a hand-edited
//! copy in the browser with `"enabled": "yes"` kept the string. This port reads a stored or served
//! value only when its JSON type fits and takes the default otherwise. The page itself never writes
//! such a value, so the two agree on everything the page can produce. Keys that this port does not
//! know are dropped, where the old object kept and re-sent them.

pub mod bark;
pub mod dialog;
mod prompts;
mod settings;
pub mod status;

pub use bark::{
    ARCHIVE_MODES, BARK_OPTIONS, BarkOption, BarkOptions, BarkValue, Field, IMAGE_MAX, LEVELS,
    LINE_MAX, Spelling, TTL_MAX, VOLUME_DEFAULT, VOLUME_MAX, VOLUME_MIN, option_by_id,
};
pub use prompts::{
    Acted, CountdownBox, DEFAULT_COUNTDOWN, FeedbackConfig, FeedbackReset, FeedbackSave,
    FeedbackUpdate, Focus, ListView, ModeBox, Order, PRESET_LABEL_MAX, PRESET_PHASE_MAX,
    PROMPT_TEXT_MAX, Preset, PromptIds, PromptKind, RESUBMIT_FOLLOWUPS_MAX, RESUBMIT_MODES,
    ResetDefaults, RowAction, RowTexts, RowView, SUFFIX_PRESETS_MAX, act, condition, countdown_box,
    cut, feedback_reset_outcome, feedback_save_notice, feedback_save_outcome, followups_from_boxes,
    leave_condition_box, list_view, load_feedback, mode_box, normalize_countdown,
    presets_from_boxes, read_followups, read_mode, read_presets,
};
pub use settings::{
    BarkTest, Change, DEFAULT_BARK_URL, DEFAULT_BARK_URL_TEMPLATE, DEFAULT_SOUND_VOLUME, Edit,
    FlagKey, NULL_ANSWER_REASON, NotificationConfig, STORAGE_KEY, Settings, SyncOutcome,
    bark_test_failed, bark_test_outcome, change_for_input, sync_notice, sync_outcome,
    url_or_default, url_template_or_default,
};

use serde_json::Value;

use crate::i18n::Params;
use crate::image_rules::Level;
use crate::jscompat;

/// What a line of the status bar says: a message of the page by its key and arguments, or a text
/// that the server gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Say {
    Key { key: &'static str, params: Params },
    Text(String),
}

/// A line for `showStatus`: what it says and how it looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub say: Say,
    pub level: Level,
}

impl Notice {
    fn key(key: &'static str, level: Level) -> Self {
        Notice {
            say: Say::Key {
                key,
                params: Params::new(),
            },
            level,
        }
    }

    fn text(text: String, level: Level) -> Self {
        Notice {
            say: Say::Text(text),
            level,
        }
    }
}

/// A number as `JSON.stringify` writes it: a whole number has no fraction, and a number that is
/// not finite is `null`.
fn js_number(x: f64) -> Value {
    // The largest whole number that a double holds exactly. Beyond it the text of JavaScript and
    // that of `serde_json` differ, and the number is left to `json_number`.
    const SAFE: f64 = 9_007_199_254_740_992.0;
    if x.is_finite() && x.fract() == 0.0 && x.abs() < SAFE {
        Value::from(x as i64)
    } else {
        jscompat::json_number(x)
    }
}
