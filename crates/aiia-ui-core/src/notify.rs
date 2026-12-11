//! The rules of the notification manager that need no browser: what a new-task event says, what a
//! fallback toast says, what a test result means, and which user agents skip the service worker.
//!
//! Each rule is checked against the real `notification-manager.js`, run in Node by
//! `tools/golden/js/ui_notify_rules.mjs`.

use serde_json::{Number, Value};

use crate::js;

pub use crate::strip_markdown::strip_markdown;

/// The title of a notification that names none.
pub const DEFAULT_TITLE: &str = "AI Intervention Agent";

/// The tag of the system notification that a new request raises.
pub const NEW_TASKS_TAG: &str = "aiia-new-tasks";

/// `JSON.stringify(x)` for a number: an integer prints without a fraction, and a number that JSON
/// cannot write becomes `null`.
pub fn json_number(x: f64) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    if x == x.trunc() && x.abs() < 9_007_199_254_740_992.0 {
        return Value::from(x as i64);
    }
    Number::from_f64(x).map_or(Value::Null, Value::Number)
}

/// `Number(value)` for a value that came out of `JSON.parse`.
pub fn json_to_number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(flag) => f64::from(u8::from(*flag)),
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => js::string_to_number(text),
        Value::Array(_) => js::string_to_number(&js::to_js_string(value)),
        Value::Object(_) => f64::NAN,
    }
}

/// `String(value || fallback)` for a value that came out of `JSON.parse`.
pub fn json_text_or(value: Option<&Value>, fallback: &str) -> String {
    match value {
        Some(value) if js::truthy(value) => js::to_js_string(value),
        _ => fallback.to_owned(),
    }
}

/// What a translation call answers when the caller has a sentence of its own, as `tOrFallback`
/// reads it. A text that is empty, or the key itself, means the language has no entry.
pub fn text_or<'a>(text: &'a str, key: &str, fallback: Option<&'a str>) -> &'a str {
    match fallback {
        Some(fallback) if text.is_empty() || text == key => fallback,
        _ => text,
    }
}

/// What the page tells the person about desktop notifications (`permissionHintKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionHintKind {
    /// The browser has not been asked yet.
    Enable,
    /// The browser will not ask again.
    Blocked,
    /// Nothing needs saying.
    None,
}

impl PermissionHintKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Enable => "enable",
            Self::Blocked => "blocked",
            Self::None => "none",
        }
    }
}

/// Snapshot fields that [`permission_hint_kind`] reads. Mirrors the plain object the old page
/// passed into `NotificationManager.permissionHintKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionHintSnapshot {
    pub supported: bool,
    /// `window.isSecureContext`. `None` when the page cannot say; that is not treated as insecure.
    pub secure: Option<bool>,
    pub enabled: bool,
    pub web_enabled: bool,
    /// `default` / `granted` / `denied`.
    pub permission: &'static str,
}

/// `NotificationManager.permissionHintKind(snapshot)`.
pub fn permission_hint_kind(snapshot: PermissionHintSnapshot) -> PermissionHintKind {
    if !snapshot.supported || snapshot.secure == Some(false) {
        return PermissionHintKind::None;
    }
    if !snapshot.enabled || !snapshot.web_enabled {
        return PermissionHintKind::None;
    }
    match snapshot.permission {
        "default" => PermissionHintKind::Enable,
        "denied" => PermissionHintKind::Blocked,
        _ => PermissionHintKind::None,
    }
}

/// `NotificationManager.summarizeNewTask` after markers are gone: white space collapses, and a text
/// of 100 code points or more ends in `…`. The length gate still uses `raw` (the text before the
/// strip), because the task list cuts a prompt at 100 and marks nothing.
pub fn summarize_plain(raw: &str, plain: &str) -> String {
    const MAX_CHARS: usize = 100;
    let text = plain
        .split(js::is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return text;
    }
    if text.chars().count() > MAX_CHARS {
        let head: String = text.chars().take(MAX_CHARS).collect();
        return format!("{head}…");
    }
    if raw.chars().count() >= MAX_CHARS {
        return format!("{text}…");
    }
    text
}

/// `NotificationManager.summarizeNewTask`: the first words of a request, on one line. Markers go
/// first (`strip_markdown`), then [`summarize_plain`].
pub fn summarize_new_task(raw: &str) -> String {
    summarize_plain(raw, &strip_markdown(raw))
}

/// What `notifyNewTasks` reads out of an event.
#[derive(Debug, Clone, PartialEq)]
pub struct NewTasks {
    /// The ids that are not empty, in order.
    pub ids: Vec<String>,
    pub count: f64,
}

/// The count that the event announces, or `None` when it announces nothing. A count that is not a
/// finite number gives way to the number of ids.
pub fn new_tasks(count: f64, ids: &[String]) -> Option<NewTasks> {
    let ids: Vec<String> = ids.iter().filter(|id| !id.is_empty()).cloned().collect();
    let count = if count.is_finite() {
        js::max(0.0, count.floor())
    } else {
        ids.len() as f64
    };
    (count > 0.0).then_some(NewTasks { ids, count })
}

/// The sentence that a new-task notification says.
#[derive(Debug, Clone, PartialEq)]
pub enum Wording {
    /// The words of the request itself.
    Summary(String),
    /// One request, named by its id.
    Named(String),
    /// Several requests, or one that says nothing, counted.
    Counted(f64),
}

impl Wording {
    /// The English sentence, for a page whose translations have no entry.
    pub fn english(&self) -> String {
        match self {
            Self::Summary(text) => text.clone(),
            Self::Named(id) => format!("New question: {id}"),
            Self::Counted(count) => format!(
                "Received {} new {}",
                js::number_to_string(*count),
                if *count == 1.0 {
                    "question"
                } else {
                    "questions"
                }
            ),
        }
    }
}

impl NewTasks {
    /// The sentence for an event with this summary. Only a single request speaks in the words of
    /// the AI. `plain` is the summary after Markdown markers are gone (the UI may strip with the
    /// JS oracle on wasm); `raw` is the summary before that strip, for the 100-code-point gate.
    pub fn wording_plain(&self, raw: &str, plain: &str) -> Wording {
        let single = self.count == 1.0;
        let summary = if single {
            summarize_plain(raw, plain)
        } else {
            String::new()
        };
        if !summary.is_empty() {
            return Wording::Summary(summary);
        }
        match self.ids.as_slice() {
            [id] if single => Wording::Named(id.clone()),
            _ => Wording::Counted(self.count),
        }
    }

    /// The sentence for an event with this summary. Only a single request speaks in the words of
    /// the AI. Strips with the host `strip_markdown` (a no-op on wasm).
    pub fn wording(&self, summary: &str) -> Wording {
        self.wording_plain(summary, &strip_markdown(summary))
    }
}

/// The channel that a result of `sendNotification` is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Web,
    Sound,
}

impl Channel {
    pub fn code(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Sound => "sound",
        }
    }
}

/// Why a system notification was not shown and the page used its fallback instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Unsupported,
    InsecureContext,
    PermissionDenied,
    PermissionDefault,
    PermissionDisabled,
    SystemNotificationFailed,
    ShowNotificationException,
}

impl Reason {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::InsecureContext => "insecure_context",
            Self::PermissionDenied => "permission_denied",
            Self::PermissionDefault => "permission_default",
            Self::PermissionDisabled => "permission_disabled",
            Self::SystemNotificationFailed => "system_notification_failed",
            Self::ShowNotificationException => "show_notification_exception",
        }
    }

    /// The translation key of the sentence that explains this reason. The two reasons that
    /// are the browser's own failures have none.
    pub fn hint_key(self) -> Option<&'static str> {
        match self {
            Self::PermissionDenied => Some("status.notifFallbackPermDenied"),
            Self::PermissionDefault => Some("status.notifFallbackPermDefault"),
            Self::PermissionDisabled => Some("status.notifFallbackPermDisabled"),
            Self::Unsupported => Some("status.notifFallbackUnsupported"),
            Self::InsecureContext => Some("status.notifFallbackInsecure"),
            Self::SystemNotificationFailed | Self::ShowNotificationException => None,
        }
    }
}

/// One entry of the answer of `sendNotification`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelResult {
    pub channel: Channel,
    pub success: bool,
    /// Set for a web channel that failed after a fallback spoke during the call.
    pub reason: Option<Reason>,
    /// The sentence that the fallback showed, when it had one.
    pub hint: Option<String>,
}

impl ChannelResult {
    pub fn new(channel: Channel, success: bool) -> Self {
        Self {
            channel,
            success,
            reason: None,
            hint: None,
        }
    }
}

/// What a test button may say about a `sendNotification` answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestOutcome {
    pub ok: bool,
    pub hint: String,
}

/// `describeTestResult`. A tried web notification decides. Without one, any channel that worked
/// counts.
pub fn describe_test_result(results: &[ChannelResult]) -> TestOutcome {
    match results.iter().find(|entry| entry.channel == Channel::Web) {
        Some(web) if web.success => TestOutcome {
            ok: true,
            hint: String::new(),
        },
        Some(web) => TestOutcome {
            ok: false,
            hint: web.hint.clone().unwrap_or_default(),
        },
        None => TestOutcome {
            ok: results.iter().any(|entry| entry.success),
            hint: String::new(),
        },
    }
}

/// The words of a fallback toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackText {
    pub toast: String,
    /// The explaining sentence when the toast carries one, else empty.
    pub hint: String,
}

/// The toast of a fallback: what arrived, then why it shows only in the page. `hint` is the
/// translated sentence for the reason. A key that came back untranslated is not a sentence.
pub fn fallback_text(title: &str, message: &str, hint: &str) -> FallbackText {
    let plain = format!("{title}: {message}");
    if hint.is_empty() || hint.starts_with("status.notifFallback") {
        return FallbackText {
            toast: plain,
            hint: String::new(),
        };
    }
    let lead = js::trim(&plain);
    let closed = lead.ends_with(['.', '!', '?', '。', '！', '？', '…']);
    let chinese = hint.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c));
    let stop = match (closed, chinese) {
        (true, _) => "",
        (false, true) => "。",
        (false, false) => ".",
    };
    let space = if chinese { "" } else { " " };
    FallbackText {
        toast: format!("{lead}{stop}{space}{hint}"),
        hint: hint.to_owned(),
    }
}

/// `_getInPageNotificationTimeoutMs` for a timeout that came from the config: milliseconds, not
/// below zero, and 5000 for a value that is not a finite number.
pub fn in_page_timeout_ms(timeout: f64) -> f64 {
    if timeout.is_finite() {
        js::max(0.0, timeout.floor())
    } else {
        5000.0
    }
}

/// `/\bElectron\//i.test(userAgent)`. An embedded webview of this kind accepts a service worker
/// notification and shows nothing, so the page does not use it.
pub fn is_electron_host(user_agent: &str) -> bool {
    const NEEDLE: &[u8] = b"electron/";
    let bytes = user_agent.as_bytes();
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    (0..bytes.len().saturating_sub(NEEDLE.len() - 1)).any(|start| {
        bytes[start..start + NEEDLE.len()].eq_ignore_ascii_case(NEEDLE)
            && (start == 0 || !is_word(bytes[start - 1]))
    })
}

/// The size of a stored text in the unit that the warning names: kilobytes with two decimals, as
/// `(bytes / 1024).toFixed(2)` writes them. A tie rounds up, which `format!` does not do.
pub fn kilobytes_text(bytes: usize) -> String {
    let hundredths = (bytes * 200 + 1024) / 2048;
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

#[cfg(test)]
mod permission_hint_tests {
    use super::{PermissionHintKind, PermissionHintSnapshot, permission_hint_kind};

    fn snap(
        supported: bool,
        secure: Option<bool>,
        enabled: bool,
        web_enabled: bool,
        permission: &'static str,
    ) -> PermissionHintSnapshot {
        PermissionHintSnapshot {
            supported,
            secure,
            enabled,
            web_enabled,
            permission,
        }
    }

    #[test]
    fn permission_hint_kind_matrix() {
        assert_eq!(
            permission_hint_kind(snap(true, Some(true), true, true, "default")),
            PermissionHintKind::Enable
        );
        assert_eq!(
            permission_hint_kind(snap(true, Some(true), true, true, "denied")),
            PermissionHintKind::Blocked
        );
        assert_eq!(
            permission_hint_kind(snap(true, Some(true), true, true, "granted")),
            PermissionHintKind::None
        );
        assert_eq!(
            permission_hint_kind(snap(false, Some(true), true, true, "default")),
            PermissionHintKind::None
        );
        assert_eq!(
            permission_hint_kind(snap(true, Some(false), true, true, "default")),
            PermissionHintKind::None
        );
        assert_eq!(
            permission_hint_kind(snap(true, None, true, true, "default")),
            PermissionHintKind::Enable
        );
        assert_eq!(
            permission_hint_kind(snap(true, Some(true), false, true, "default")),
            PermissionHintKind::None
        );
        assert_eq!(
            permission_hint_kind(snap(true, Some(true), true, false, "denied")),
            PermissionHintKind::None
        );
    }
}

#[cfg(test)]
mod summarize_plain_tests {
    use super::{NewTasks, Wording, strip_markdown, summarize_plain};

    /// A Markdown link whose markers push `raw` past 100 code points while the visible text stays
    /// short. The ellipsis must still appear when the gate uses `raw`, and must not when the gate
    /// is fed the stripped text by mistake (the pre-strip bug in `deliver`).
    #[test]
    fn ellipsis_follows_raw_length_not_plain_length() {
        let raw = format!("[hi](http://example.com/{})", "a".repeat(120));
        let plain = strip_markdown(&raw);
        assert!(
            raw.chars().count() >= 100,
            "raw must be long enough for the gate"
        );
        assert!(
            plain.chars().count() < 100,
            "plain must stay under the gate: {plain:?}"
        );
        let got = summarize_plain(&raw, &plain);
        assert!(got.ends_with('…'), "expected ellipsis, got {got:?}");
        let mistaken = summarize_plain(&plain, &plain);
        assert!(
            !mistaken.ends_with('…'),
            "pre-stripped gate must not add ellipsis: {mistaken:?}"
        );
    }

    /// `deliver` calls `wording_plain(raw, ui_strip(raw))`. That path must keep the ellipsis when
    /// only the Markdown markers made the summary long.
    #[test]
    fn wording_plain_keeps_ellipsis_for_long_markdown() {
        let raw = format!("[hi](http://example.com/{})", "a".repeat(120));
        let plain = strip_markdown(&raw);
        let tasks = NewTasks {
            ids: vec!["task-1".to_owned()],
            count: 1.0,
        };
        match tasks.wording_plain(&raw, &plain) {
            Wording::Summary(text) => {
                assert!(text.ends_with('…'), "expected ellipsis, got {text:?}");
                assert!(text.starts_with("hi"), "visible text should lead: {text:?}");
            }
            other => panic!("expected Summary wording, got {other:?}"),
        }
        match tasks.wording_plain(&plain, &plain) {
            Wording::Summary(text) => assert!(
                !text.ends_with('…'),
                "mistaken pre-strip path must stay short: {text:?}"
            ),
            other => panic!("expected Summary wording, got {other:?}"),
        }
    }
}
