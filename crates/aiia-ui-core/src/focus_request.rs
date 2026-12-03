//! The request to put the caret in the answer box when the next task shows.
//!
//! These are `requestFeedbackInputFocus` and `maybeApplyPendingInputFocus` of `multi_task.js`. A
//! caller that is about to switch the page asks for the focus, and the details of the task ask
//! again when they are on screen. The request stands for a few seconds, so a task that loads late
//! does not take the focus from whatever the user went to.

/// How long a request stands, in milliseconds.
pub const FRESH_MS: f64 = 8_000.0;

/// What the page offers to take the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The page has no answer box, or the box cannot take the focus.
    Missing,
    /// The box is there and its own style hides it (`display: none`).
    Hidden,
    /// The box is there and can take the focus.
    Shown,
}

/// What to do with a request and the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Leave the request as it is. A later call may still use it.
    Keep,
    /// End the request and do not focus.
    Forget,
    /// End the request and put the caret in the box.
    Focus,
}

/// `maybeApplyPendingInputFocus`. `requested_at` is the time of the request in milliseconds since
/// the epoch, and 0 when there is none. A `NaN` counts as no request, as it does in the script,
/// where `!requestedAt` is true for it.
pub fn apply(requested_at: f64, now: f64, hidden: bool, field: Field) -> Step {
    if requested_at == 0.0 || requested_at.is_nan() || now - requested_at > FRESH_MS {
        return Step::Keep;
    }
    if hidden {
        return Step::Keep;
    }
    match field {
        Field::Missing => Step::Keep,
        Field::Hidden => Step::Forget,
        Field::Shown => Step::Focus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_older_than_the_window_is_left_alone() {
        assert_eq!(apply(1_000.0, 9_000.0, false, Field::Shown), Step::Focus);
        assert_eq!(apply(1_000.0, 9_001.0, false, Field::Shown), Step::Keep);
    }

    #[test]
    fn no_request_and_a_nan_request_do_nothing() {
        assert_eq!(apply(0.0, 5.0, false, Field::Shown), Step::Keep);
        assert_eq!(apply(f64::NAN, 5.0, false, Field::Shown), Step::Keep);
    }

    #[test]
    fn a_hidden_page_keeps_the_request_and_a_hidden_box_ends_it() {
        assert_eq!(apply(10.0, 20.0, true, Field::Shown), Step::Keep);
        assert_eq!(apply(10.0, 20.0, false, Field::Hidden), Step::Forget);
        assert_eq!(apply(10.0, 20.0, false, Field::Missing), Step::Keep);
    }
}
