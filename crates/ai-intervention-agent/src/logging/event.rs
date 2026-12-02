//! The `event=name key=value` line, and the macros that log it.

use std::borrow::Cow;
use std::fmt::Write as _;

use unicode_general_category::{GeneralCategory, get_general_category};

use crate::pycompat::{self, float_repr};

/// A value that `event!` can print. The text is what Python's `str()` and `repr()` give for the
/// same value.
pub trait EventValue {
    fn render(&self) -> String;
}

/// `event=name`, then each context pair as ` key=value`, in the order given.
pub fn format_event(name: &str, context: &[(&str, &dyn EventValue)]) -> String {
    let mut line = format!("event={name}");
    for (key, value) in context {
        let _ = write!(line, " {key}={}", value.render());
    }
    line
}

/// A string is printed as it is when that keeps the line unambiguous. An empty string, or one
/// with white space, `=`, a quote or a backslash, is printed as Python's `repr` would.
pub(crate) fn render_str(value: &str) -> String {
    let plain = !value.is_empty()
        && !value
            .chars()
            .any(|c| pycompat::is_space(c) || matches!(c, '=' | '"' | '\'' | '\\'));
    if plain {
        value.to_owned()
    } else {
        python_repr(value)
    }
}

/// `repr(value)` for a Python `str`.
fn python_repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(value.len() + 2);
    out.push(quote);
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if !c.is_ascii() && is_printable(c) => out.push(c),
            c => {
                let code = u32::from(c);
                let _ = if code <= 0xff {
                    write!(out, "\\x{code:02x}")
                } else if code <= 0xffff {
                    write!(out, "\\u{code:04x}")
                } else {
                    write!(out, "\\U{code:08x}")
                };
            }
        }
    }
    out.push(quote);
    out
}

/// `str.isprintable()` for one character outside ASCII: not a control, format, private-use or
/// unassigned character, and not a separator. A Rust string cannot hold a surrogate, which is
/// the one other category that Python refuses to print.
fn is_printable(c: char) -> bool {
    !matches!(
        get_general_category(c),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::PrivateUse
            | GeneralCategory::Unassigned
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator
            | GeneralCategory::SpaceSeparator
    )
}

impl EventValue for str {
    fn render(&self) -> String {
        render_str(self)
    }
}

impl EventValue for String {
    fn render(&self) -> String {
        render_str(self)
    }
}

impl EventValue for Cow<'_, str> {
    fn render(&self) -> String {
        render_str(self)
    }
}

impl EventValue for bool {
    fn render(&self) -> String {
        String::from(if *self { "True" } else { "False" })
    }
}

impl EventValue for f64 {
    fn render(&self) -> String {
        float_repr(*self)
    }
}

impl<T: EventValue + ?Sized> EventValue for &T {
    fn render(&self) -> String {
        (**self).render()
    }
}

/// `None` prints as Python's `None`.
impl<T: EventValue> EventValue for Option<T> {
    fn render(&self) -> String {
        self.as_ref()
            .map_or_else(|| "None".to_owned(), EventValue::render)
    }
}

macro_rules! integer_event_values {
    ($($int:ty),* $(,)?) => {
        $(
            impl EventValue for $int {
                fn render(&self) -> String {
                    self.to_string()
                }
            }
        )*
    };
}

integer_event_values!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

/// Logs one line that is easy to grep, at INFO: `event=name key=value ...`.
///
/// The logger is the module of the call. A `target:` names another one, as in `tracing`.
///
/// ```
/// use ai_intervention_agent::event;
///
/// let id = "t-1";
/// event!("feedback_received", task_id = id, ok = true);
/// event!(target: "ai_intervention_agent::web", "feedback_received");
/// ```
#[macro_export]
macro_rules! event {
    (target: $target:expr, $name:expr $(, $key:ident = $value:expr)* $(,)?) => {
        ::tracing::info!(
            target: $target,
            "{}",
            $crate::logging::format_event(
                $name,
                &[$((::core::stringify!($key), &$value as &dyn $crate::logging::EventValue)),*],
            )
        )
    };
    ($name:expr $(, $key:ident = $value:expr)* $(,)?) => {
        ::tracing::info!(
            "{}",
            $crate::logging::format_event(
                $name,
                &[$((::core::stringify!($key), &$value as &dyn $crate::logging::EventValue)),*],
            )
        )
    };
}
