//! The status pill of the task stream: what `#sse-status-indicator` says in each state.
//!
//! Replaces `_resolveSseStatusLabel`, `_sseStatusWords` and the attribute writes of
//! `_setSseStatus` (`multi_task.js:888-964`). The machine says which state the pill shows
//! (`Effect::Status`). This module decides the words, and a [`crate::tasks_sync::page::Page`]
//! writes them.

use crate::state::ConnState;

/// What the pill carries after a change of state. The keys go onto the elements as well, so that
/// a change of language translates the words of the state that the pill is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pill {
    /// `data-sse-state`.
    pub state: &'static str,
    /// `title` and `aria-label`: the long description.
    pub description: String,
    /// `data-i18n-title` and `data-i18n-aria-label`.
    pub description_key: &'static str,
    /// `data-i18n` of the `.sse-status-label` inside the pill.
    pub words_key: &'static str,
    /// The text of `.sse-status-label`: the short words.
    pub words: String,
}

/// A text from the translation table, or `fallback` when the table gives an empty text or the key
/// itself, which is what a missing entry looks like (`typeof v === "string" && v.length > 0 &&
/// v !== key`).
fn text_or(translated: String, key: &str, fallback: &str) -> String {
    if translated.is_empty() || translated == key {
        fallback.to_owned()
    } else {
        translated
    }
}

/// The key and the English fallback of the long description of a state.
const fn description_of(state: ConnState) -> (&'static str, &'static str) {
    match state {
        ConnState::Connected => (
            "page.sseStatus.connected",
            "Connected. Live updates are on.",
        ),
        ConnState::Reconnecting => ("page.sseStatus.reconnecting", "Reconnecting\u{2026}"),
        ConnState::Disconnected => (
            "page.sseStatus.disconnected",
            "Disconnected. Retrying automatically.",
        ),
    }
}

/// The key and the English fallback of the short words of a state. Reconnecting is short enough
/// to be both.
const fn words_of(state: ConnState) -> (&'static str, &'static str) {
    match state {
        ConnState::Connected => ("page.sseStatus.label", "Live"),
        ConnState::Reconnecting => ("page.sseStatus.reconnecting", "Reconnecting\u{2026}"),
        ConnState::Disconnected => ("page.sseStatus.labelDisconnected", "Offline"),
    }
}

/// The pill for a state. `translate` is the lookup of the page: the text of a key, or the key.
pub fn pill(state: ConnState, translate: impl Fn(&str) -> String) -> Pill {
    let (description_key, description_fallback) = description_of(state);
    let (words_key, words_fallback) = words_of(state);
    Pill {
        state: state.as_str(),
        description: text_or(
            translate(description_key),
            description_key,
            description_fallback,
        ),
        description_key,
        words_key,
        words: text_or(translate(words_key), words_key, words_fallback),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo(key: &str) -> String {
        key.to_owned()
    }

    #[test]
    fn without_a_translation_the_pill_speaks_english() {
        let connected = pill(ConnState::Connected, echo);
        assert_eq!(connected.state, "connected");
        assert_eq!(connected.description, "Connected. Live updates are on.");
        assert_eq!(connected.description_key, "page.sseStatus.connected");
        assert_eq!(connected.words, "Live");
        assert_eq!(connected.words_key, "page.sseStatus.label");

        let reconnecting = pill(ConnState::Reconnecting, echo);
        assert_eq!(reconnecting.state, "reconnecting");
        assert_eq!(reconnecting.description, "Reconnecting\u{2026}");
        assert_eq!(reconnecting.words, "Reconnecting\u{2026}");
        assert_eq!(reconnecting.description_key, reconnecting.words_key);

        let disconnected = pill(ConnState::Disconnected, echo);
        assert_eq!(disconnected.state, "disconnected");
        assert_eq!(
            disconnected.description,
            "Disconnected. Retrying automatically."
        );
        assert_eq!(disconnected.words, "Offline");
        assert_eq!(disconnected.words_key, "page.sseStatus.labelDisconnected");
    }

    #[test]
    fn a_translation_replaces_the_fallback_and_an_empty_one_does_not() {
        let table = |key: &str| match key {
            "page.sseStatus.label" => "Live".to_owned(),
            "page.sseStatus.connected" => "已连接".to_owned(),
            "page.sseStatus.labelDisconnected" => String::new(),
            other => other.to_owned(),
        };
        let connected = pill(ConnState::Connected, table);
        assert_eq!(connected.description, "已连接");
        assert_eq!(connected.words, "Live");
        let disconnected = pill(ConnState::Disconnected, table);
        assert_eq!(disconnected.words, "Offline", "an empty text is a miss");
    }

    #[test]
    fn the_three_states_have_three_different_words_keys_and_words() {
        let states = [
            ConnState::Connected,
            ConnState::Reconnecting,
            ConnState::Disconnected,
        ];
        let pills: Vec<Pill> = states.iter().map(|state| pill(*state, echo)).collect();
        for (index, left) in pills.iter().enumerate() {
            for right in &pills[index + 1..] {
                assert_ne!(left.words, right.words);
                assert_ne!(left.words_key, right.words_key);
                assert_ne!(left.description, right.description);
            }
        }
    }
}
