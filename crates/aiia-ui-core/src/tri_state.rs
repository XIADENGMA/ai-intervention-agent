//! The rules of the tri-state panel: which words are states and modes, what each state writes to
//! `role` and the `aria-*` attributes, what the first state of a panel is, and which parts of the
//! address override the start (`tri-state-panel.js`, `tri-state-panel-bootstrap.js`).
//!
//! The panel is hidden in its default state, `ready`. The address can show another one, to look at
//! it: `?aiia_tri_state=error&aiia_tri_state_error=network`.

pub const VERSION: &str = "1.0.0";

/// `VALID_STATES`. Each one is a branch of the panel, except `ready`, which shows none.
pub const STATES: [&str; 5] = ["skeleton", "loading", "empty", "error", "ready"];
/// `ERROR_MODES`.
pub const ERROR_MODES: [&str; 4] = ["network", "server_500", "timeout", "unknown"];
/// `EMPTY_MODES`.
pub const EMPTY_MODES: [&str; 2] = ["default", "filtered"];

pub const DEFAULT_STATE: &str = "ready";
pub const DEFAULT_ERROR_MODE: &str = "unknown";
pub const DEFAULT_EMPTY_MODE: &str = "default";

/// The parameters of the address that override the start.
pub const PARAM_STATE: &str = "aiia_tri_state";
pub const PARAM_ERROR_MODE: &str = "aiia_tri_state_error";
pub const PARAM_EMPTY_MODE: &str = "aiia_tri_state_empty";

/// The attribute of an element in the panel that names the action of a click on it.
pub const ACTION_ATTRIBUTE: &str = "data-tsp-action";

/// What the old loader fires at `document` when the panel package is there.
pub const READY_EVENT: &str = "aiia:tri-state-panel-ready";

/// What `setState` writes next to `data-state`. An error is read out at once, the rest politely,
/// and the two states that wait for content tell assistive technology that the panel is busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Aria {
    pub role: &'static str,
    pub live: &'static str,
    pub busy: &'static str,
}

/// The attributes of `state`, or `None` when it is no state and `setState` must change nothing.
pub fn state_aria(state: &str) -> Option<Aria> {
    if !STATES.contains(&state) {
        return None;
    }
    let error = state == "error";
    let waiting = state == "skeleton" || state == "loading";
    Some(Aria {
        role: if error { "alert" } else { "status" },
        live: if error { "assertive" } else { "polite" },
        busy: if waiting { "true" } else { "false" },
    })
}

pub fn is_error_mode(mode: &str) -> bool {
    ERROR_MODES.contains(&mode)
}

pub fn is_empty_mode(mode: &str) -> bool {
    EMPTY_MODES.contains(&mode)
}

/// `dataset.x || default`: an attribute that is missing or empty gives the default.
pub fn or_default<'a>(stored: Option<&'a str>, default: &'a str) -> &'a str {
    stored.filter(|text| !text.is_empty()).unwrap_or(default)
}

/// The last step of the constructor: a first state that is a non-empty text is written, even
/// when it is no state, and then `setState` ignores it. Without one, a panel that has no
/// `data-state` gets the default, and one that has it keeps it. `None` means: write nothing.
pub fn first_state<'a>(initial: Option<&'a str>, current: Option<&str>) -> Option<&'a str> {
    match initial {
        Some(state) if !state.is_empty() => Some(state),
        _ if current.is_none_or(str::is_empty) => Some(DEFAULT_STATE),
        _ => None,
    }
}

/// What the address asks for. Each field is set only for a value that is on its list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DebugOverrides {
    pub state: Option<String>,
    pub error_mode: Option<String>,
    pub empty_mode: Option<String>,
}

impl DebugOverrides {
    /// `getDebugOverrides`, from the decoded values of the three parameters.
    pub fn from_params(state: Option<&str>, error: Option<&str>, empty: Option<&str>) -> Self {
        let keep = |value: Option<&str>, allowed: &dyn Fn(&str) -> bool| {
            value.filter(|text| allowed(text)).map(str::to_owned)
        };
        Self {
            state: keep(state, &|text| STATES.contains(&text)),
            error_mode: keep(error, &is_error_mode),
            empty_mode: keep(empty, &is_empty_mode),
        }
    }
}

/// The line that the old bootstrap wrote with `console.debug` once the panel was mounted.
pub fn mounted_line(state: &str, error_mode: &str, empty_mode: &str) -> String {
    format!(
        "[tri-state-panel] mounted (state={state}, errorMode={error_mode}, emptyMode={empty_mode})"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_has_its_attributes_and_a_word_that_is_no_state_has_none() {
        let cases = [
            ("skeleton", Some(("status", "polite", "true"))),
            ("loading", Some(("status", "polite", "true"))),
            ("empty", Some(("status", "polite", "false"))),
            ("error", Some(("alert", "assertive", "false"))),
            ("ready", Some(("status", "polite", "false"))),
            ("", None),
            ("Ready", None),
            ("ready ", None),
            ("length", None),
        ];
        for (state, want) in cases {
            let got = state_aria(state).map(|aria| (aria.role, aria.live, aria.busy));
            assert_eq!(got, want, "{state:?}");
        }
    }

    #[test]
    fn a_stored_value_that_is_empty_counts_as_missing() {
        assert_eq!(or_default(Some("error"), DEFAULT_STATE), "error");
        assert_eq!(or_default(Some(""), DEFAULT_STATE), "ready");
        assert_eq!(or_default(None, DEFAULT_ERROR_MODE), "unknown");
    }

    #[test]
    fn the_first_state_is_the_given_one_or_the_default_for_a_panel_without_a_state() {
        let cases = [
            (Some("error"), None, Some("error")),
            (Some("error"), Some("empty"), Some("error")),
            // Not a state: it is handed to `setState`, which ignores it, and nothing else is tried.
            (Some("bogus"), None, Some("bogus")),
            (Some(""), None, Some("ready")),
            (Some(""), Some(""), Some("ready")),
            (Some(""), Some("empty"), None),
            (None, None, Some("ready")),
            (None, Some("loading"), None),
        ];
        for (initial, current, want) in cases {
            assert_eq!(
                first_state(initial, current),
                want,
                "{initial:?} {current:?}"
            );
        }
    }

    #[test]
    fn only_values_on_the_lists_override_the_start() {
        let got = DebugOverrides::from_params(Some("error"), Some("server_500"), Some("filtered"));
        assert_eq!(
            got,
            DebugOverrides {
                state: Some("error".into()),
                error_mode: Some("server_500".into()),
                empty_mode: Some("filtered".into()),
            }
        );
        let got = DebugOverrides::from_params(Some("Error"), Some(""), Some("network"));
        assert_eq!(got, DebugOverrides::default());
        assert_eq!(
            DebugOverrides::from_params(None, Some("timeout"), None).error_mode,
            Some("timeout".into())
        );
    }

    #[test]
    fn the_mounted_line_names_state_and_both_modes() {
        assert_eq!(
            mounted_line("error", "network", "default"),
            "[tri-state-panel] mounted (state=error, errorMode=network, emptyMode=default)"
        );
    }
}
