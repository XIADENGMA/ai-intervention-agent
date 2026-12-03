//! The version rules of the service manager.
//!
//! Many MCP processes share one Web UI, so the Web UI on the port can be older than the process
//! that finds it. These rules read the release of a version text, say whether one release is older
//! than another, and word the note that tells a person that an older Web UI stays.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use serde_json::Value;

use crate::pycompat::{decimal_digit, is_space};

use super::MANAGER_LOGGER;

/// What a Web UI answers when it does not know its own version, and what this process uses
/// when it does not know its own. A version in this list is never compared (`_UNKNOWN_VERSIONS`).
pub const UNKNOWN_VERSIONS: [&str; 3] = ["", "unknown", "0.0.0+local"];

/// How long a replaced Web UI has to give up its port, in seconds (`_REPLACE_EXIT_WAIT_SECONDS`).
pub const REPLACE_EXIT_WAIT_SECONDS: f64 = 10.0;

/// Why an older Web UI stays when it still holds a task (`_REPLACE_BUSY`).
pub const REPLACE_BUSY: &str =
    "它还有任务没处理完，先继续复用它，空闲之后本 MCP 服务会把它换成当前版本";

/// Why an older Web UI stays when the switch is off (`_REPLACE_OFF`).
pub const REPLACE_OFF: &str = "web_ui.replace_older_web_ui 是 false，不替换旧版 Web UI（改成 true，它空闲时本 MCP 服务就会把它换成当前版本），这里继续复用它";

/// The reason that `_warn_if_other_version` gives when the caller names none.
pub const DEFAULT_KEPT: &str = "这里继续复用它";

/// Python's `int()` refuses a number of more digits than this (`sys.int_info.default_max_str_digits`).
const MAX_INT_DIGITS: usize = 4300;

/// The version of this build. Python reads it from the metadata of the installed package.
pub const fn own_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// What `int()` says about a number of digits that it refuses.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "Exceeds the limit ({MAX_INT_DIGITS} digits) for integer string conversion: value has {0} digits; use sys.set_int_max_str_digits() to increase the limit"
)]
pub struct ReleaseError(pub usize);

/// The release part of a version as numbers, without trailing zeros.
///
/// A part is kept as digits without leading zeros. Two parts compare as the integers do, and a
/// part of any length is allowed up to the limit of `int()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release(Vec<String>);

impl Release {
    /// The numbers as text, the way `str(int)` writes them.
    pub fn parts(&self) -> &[String] {
        &self.0
    }
}

impl Ord for Release {
    /// Python compares tuples one element at a time, and a tuple that is the start of the other
    /// is the smaller.
    fn cmp(&self, other: &Self) -> Ordering {
        for (mine, theirs) in self.0.iter().zip(&other.0) {
            let order = mine.len().cmp(&theirs.len()).then_with(|| mine.cmp(theirs));
            if order != Ordering::Equal {
                return order;
            }
        }
        self.0.len().cmp(&other.0.len())
    }
}

impl PartialOrd for Release {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The run of decimal digits (category Nd, in any script) at the start of `text`.
fn leading_digits(text: &str) -> &str {
    let end = text
        .char_indices()
        .find(|(_, c)| decimal_digit(*c).is_none())
        .map_or(text.len(), |(index, _)| index);
    &text[..end]
}

/// `int(digits)` as the digits of the number: no leading zeros, ASCII.
fn integer_text(digits: &str) -> Result<String, ReleaseError> {
    let count = digits.chars().count();
    if count > MAX_INT_DIGITS {
        return Err(ReleaseError(count));
    }
    let ascii: String = digits
        .chars()
        .filter_map(decimal_digit)
        .map(|value| char::from(b'0' + value))
        .collect();
    let trimmed = ascii.trim_start_matches('0');
    Ok(if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    })
}

/// `_release_numbers`: the release of a version text, `None` when the text does not start with
/// a number or is not text.
///
/// `1.9.1rc1`, `1.9.1.dev0` and `1.9.1+local` all give `1.9.1`: the comparison is about releases.
/// The pattern is `\s*v?(\d+(?:\.\d+)*)`, with the Unicode meaning of `\s` and `\d`.
pub fn release_numbers(text: &Value) -> Result<Option<Release>, ReleaseError> {
    match text.as_str() {
        Some(text) => release_of(text),
        None => Ok(None),
    }
}

/// [`release_numbers`] for a value that is known to be text.
pub fn release_of(text: &str) -> Result<Option<Release>, ReleaseError> {
    let rest = text.trim_start_matches(is_space);
    let mut rest = rest.strip_prefix('v').unwrap_or(rest);
    let first = leading_digits(rest);
    if first.is_empty() {
        return Ok(None);
    }
    let mut digits = vec![first];
    rest = &rest[first.len()..];
    // A dot belongs to the number only when a digit follows it.
    while let Some(after_dot) = rest.strip_prefix('.') {
        let more = leading_digits(after_dot);
        if more.is_empty() {
            break;
        }
        digits.push(more);
        rest = &after_dot[more.len()..];
    }
    let mut numbers = digits
        .into_iter()
        .map(integer_text)
        .collect::<Result<Vec<_>, _>>()?;
    while numbers.len() > 1 && numbers.last().is_some_and(|last| last == "0") {
        numbers.pop();
    }
    Ok(Some(Release(numbers)))
}

/// `_is_older_than_this_process`: does `theirs` name a release older than `ours`?
///
/// `false` when either side has no version that can be read. A Web UI that does not say what it
/// is (an old release, or another program) is never replaced.
pub fn is_older_than(ours: &str, theirs: &Value) -> Result<bool, ReleaseError> {
    let Some(theirs) = theirs.as_str() else {
        return Ok(false);
    };
    if UNKNOWN_VERSIONS.contains(&theirs) || UNKNOWN_VERSIONS.contains(&ours) {
        return Ok(false);
    }
    let older = release_of(theirs)?;
    let newer = release_of(ours)?;
    Ok(matches!((older, newer), (Some(older), Some(newer)) if older < newer))
}

/// The note for a Web UI of another version, and the kind that keys it, or `None` when there is
/// nothing to say (`_warn_if_other_version` before it logs).
///
/// A version that is not text, an unknown version on either side and equal versions give `None`.
/// `kept` says why the Web UI was not replaced.
pub fn other_version_note(
    port: i64,
    ours: &str,
    theirs: &Value,
    kept: &str,
) -> Option<(String, String)> {
    let theirs = theirs.as_str()?;
    if UNKNOWN_VERSIONS.contains(&theirs) || UNKNOWN_VERSIONS.contains(&ours) || theirs == ours {
        return None;
    }
    let message = format!(
        "端口 {port} 上已有的 Web UI 是 {theirs} 版，本 MCP 服务是 {ours} 版；\
         它是另一个 MCP 进程（或升级前的进程）启动的，{kept}，\
         新版本带来的功能可能还没生效。要换成当前版本：先停掉旧的 Web UI 进程\
         （lsof -nP -iTCP:{port} -sTCP:LISTEN 找到它），\
         或者把 web_ui.port 换成别的端口"
    );
    Some((format!("version:{theirs}"), message))
}

/// The notes about the Web UI that were written, so that a problem is noted once.
///
/// Every tool call checks the health of the Web UI. The same problem must not fill the log with
/// a line for each call. The memory lives as long as the process (`_HEALTH_NOTES_SEEN`).
#[derive(Debug, Default)]
pub struct HealthNotes {
    seen: Mutex<HashSet<(String, i64, String)>>,
}

impl HealthNotes {
    pub fn new() -> Self {
        Self::default()
    }

    /// `_note_health_once`: one WARNING for each `(host, port, kind)`. Returns whether this call
    /// wrote it.
    pub fn warn_once(&self, host: &str, port: i64, kind: &str, message: &str) -> bool {
        let first = self
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((host.to_owned(), port, kind.to_owned()));
        if first {
            tracing::warn!(target: MANAGER_LOGGER, "{message}");
        }
        first
    }

    /// `_warn_if_other_version`: say once that the Web UI on the port is of another version.
    pub fn warn_if_other_version(
        &self,
        host: &str,
        port: i64,
        ours: &str,
        theirs: &Value,
        kept: &str,
    ) {
        if let Some((kind, message)) = other_version_note(port, ours, theirs, kept) {
            self.warn_once(host, port, &kind, &message);
        }
    }

    /// `reset_web_ui_check_memory_for_testing` for the notes.
    pub fn forget(&self) {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn release(text: &str) -> Vec<String> {
        release_of(text)
            .expect("digits")
            .expect("a release")
            .parts()
            .to_vec()
    }

    #[test]
    fn a_release_ends_where_the_numbers_end() {
        assert_eq!(release("1.9.2"), ["1", "9", "2"]);
        assert_eq!(release("  v1.10.0rc1"), ["1", "10"]);
        assert_eq!(release("1.9.1+local"), ["1", "9", "1"]);
        assert_eq!(release("1..2"), ["1"]);
        assert_eq!(release("1.2."), ["1", "2"]);
        assert_eq!(release("0.0.0"), ["0"]);
        assert_eq!(release("007.08"), ["7", "8"]);
    }

    #[test]
    fn digits_of_other_scripts_count_as_digits() {
        assert_eq!(release("\u{661}.\u{662}"), ["1", "2"]);
        assert_eq!(release("\u{ff11}\u{ff10}.\u{ff12}"), ["10", "2"]);
    }

    #[test]
    fn text_that_does_not_start_with_a_number_has_no_release() {
        for text in ["", "v", "V1.2", "v 1.2", ".5", "rc1", "abc"] {
            assert_eq!(release_of(text), Ok(None), "{text:?}");
        }
        assert_eq!(release_numbers(&json!(12)), Ok(None));
        assert_eq!(release_numbers(&Value::Null), Ok(None));
    }

    #[test]
    fn a_number_of_too_many_digits_is_the_error_of_int() {
        let limit = "9".repeat(4300);
        assert!(release_of(&limit).is_ok());
        let over = "9".repeat(4301);
        assert_eq!(release_of(&over), Err(ReleaseError(4301)));
        // Leading zeros count as digits.
        assert!(release_of(&format!("{}1", "0".repeat(4300))).is_err());
    }

    #[test]
    fn releases_compare_as_tuples_of_integers() {
        let older = release_of("1.9.2").unwrap().unwrap();
        let newer = release_of("1.10").unwrap().unwrap();
        assert!(older < newer);
        assert!(release_of("1.9").unwrap() < release_of("1.9.1").unwrap());
        assert_eq!(release_of("1.0.0").unwrap(), release_of("1").unwrap());
        let huge = release_of(&format!("1{}", "0".repeat(60)))
            .unwrap()
            .unwrap();
        let big = release_of(&format!("9{}", "9".repeat(59)))
            .unwrap()
            .unwrap();
        assert!(big < huge);
    }

    #[test]
    fn only_a_readable_older_release_is_older() {
        assert_eq!(is_older_than("1.9.2", &json!("1.9.1")), Ok(true));
        assert_eq!(is_older_than("1.9.2", &json!("1.9.2rc1")), Ok(false));
        assert_eq!(is_older_than("1.9.2", &json!("1.10.0")), Ok(false));
        assert_eq!(is_older_than("1.9.2", &json!("unknown")), Ok(false));
        assert_eq!(is_older_than("1.9.2", &json!(1)), Ok(false));
        assert_eq!(is_older_than("", &json!("1.0")), Ok(false));
        assert_eq!(is_older_than("1.9.2", &json!("dev")), Ok(false));
        assert!(is_older_than("1.9.2", &json!("9".repeat(4301))).is_err());
    }

    #[test]
    fn the_note_names_both_versions_and_the_port() {
        let (kind, message) =
            other_version_note(8080, "1.9.2", &json!("1.8.0"), REPLACE_BUSY).expect("note");
        assert_eq!(kind, "version:1.8.0");
        assert!(
            message.starts_with("端口 8080 上已有的 Web UI 是 1.8.0 版，本 MCP 服务是 1.9.2 版；")
        );
        assert!(message.contains("lsof -nP -iTCP:8080 -sTCP:LISTEN"));
        assert!(other_version_note(8080, "1.9.2", &json!("1.9.2"), DEFAULT_KEPT).is_none());
    }

    #[test]
    fn a_note_is_written_once_for_each_host_port_and_kind() {
        let notes = HealthNotes::new();
        assert!(notes.warn_once("127.0.0.1", 80, "k", "m"));
        assert!(!notes.warn_once("127.0.0.1", 80, "k", "m"));
        assert!(notes.warn_once("127.0.0.1", 81, "k", "m"));
        assert!(notes.warn_once("0.0.0.0", 80, "k", "m"));
        assert!(notes.warn_once("127.0.0.1", 80, "other", "m"));
        notes.forget();
        assert!(notes.warn_once("127.0.0.1", 80, "k", "m"));
    }
}
