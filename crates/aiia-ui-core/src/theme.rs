//! The theme setting and its rules, from `theme.js` (`ThemeManager`).
//!
//! The setting is `auto`, `light` or `dark`. `auto` follows `prefers-color-scheme`. The rules
//! below keep the setting and the system preference, and answer each event of the page with the
//! list of things the page must then do, in order: [`Op`]. The page runs the list. It does the
//! reads that the rules need (the media query, the stored setting, the buttons) before it asks.
//!
//! The recording is `contract/vectors/ui_theme.json.gz`. It comes from the real script in a fake
//! browser.

/// The `localStorage` key of the setting, shared with the inline script in the page head.
pub const STORAGE_KEY: &str = "theme-preference";

/// The `theme-color` of the browser chrome for the dark and the light theme.
pub const DARK_COLOR: &str = "#1a1a1f";
pub const LIGHT_COLOR: &str = "#f8fafc";

/// The text key of each label, from `locales/*.json`.
pub const LABEL_AUTO: &str = "theme.auto";
pub const LABEL_LIGHT: &str = "theme.light";
pub const LABEL_DARK: &str = "theme.dark";

/// A theme setting.
///
/// `init` of the old script takes the stored text as it stands and does not check it. A value
/// that is none of the three words therefore becomes the setting. It shows as no `data-theme`,
/// the dark `theme-color`, and the label of `auto`. [`Theme::Other`] keeps that text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
    Other(String),
}

impl Theme {
    /// One of the three words of `THEMES`. Anything else is `None`.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "auto" => Some(Self::Auto),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    /// A setting read from the storage: a word of the three, or [`Theme::Other`] with the text.
    pub fn from_stored(text: &str) -> Self {
        Self::parse(text).unwrap_or_else(|| Self::Other(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Other(text) => text,
        }
    }
}

/// What `matchMedia('(prefers-color-scheme: light)')` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Light,
    Dark,
}

impl System {
    fn from_light(light: bool) -> Self {
        if light { Self::Light } else { Self::Dark }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

/// Which of the three texts a button label shows. A setting that is none of the three shows
/// the text of `auto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    Auto,
    Light,
    Dark,
}

impl Label {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Auto => LABEL_AUTO,
            Self::Light => LABEL_LIGHT,
            Self::Dark => LABEL_DARK,
        }
    }

    /// The label text. A text that is empty falls back to the text of `auto`, as `labels[x] ||
    /// labels.auto` does in the old script.
    pub fn text(self, translate: impl Fn(&str) -> String) -> String {
        let own = translate(self.key());
        if own.is_empty() {
            translate(LABEL_AUTO)
        } else {
            own
        }
    }
}

/// One thing that the page must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Listen to changes of the media query. Asked once.
    WatchSystem,
    /// Listen to `storage` events of `window`. Asked once.
    WatchStorage,
    /// Listen to `aiia:langchange` on `window`. Asked once.
    WatchLanguage,
    /// Bind the toggle button at this index of `.theme-toggle-btn`: a click listener and the
    /// attribute `data-theme-bound="true"`.
    Bind(usize),
    /// `localStorage.setItem`. A failure is a warning.
    Save(String),
    /// Set `data-theme` on `<html>`, or remove the attribute.
    Html(Option<String>),
    /// Write the `content` of `meta[name="theme-color"]`, which the page makes when it is absent.
    Meta(&'static str),
    /// Fire `theme-changed` at `window` with `{ theme, mode }`. `theme` is the theme that shows,
    /// `mode` the setting that was applied.
    Announce { theme: Option<String>, mode: String },
    /// Write every `.theme-toggle-btn`: the classes `is-light` and `is-auto`, and the label as
    /// `aria-label` and `title`.
    Buttons {
        light: bool,
        auto: bool,
        label: Label,
    },
}

/// What `init` needs to know, read from the page before the call.
#[derive(Debug, Clone, Copy)]
pub struct InitInput<'a> {
    /// `matchMedia(...).matches`, or `None` when the browser has no `matchMedia`.
    pub prefers_light: Option<bool>,
    /// The stored setting, or `None` when there is none or the storage failed.
    pub saved: Option<&'a str>,
    /// The setting when nothing is stored.
    pub default: &'a Theme,
    /// For each `.theme-toggle-btn`, whether it has `data-theme-bound` already.
    pub bound: &'a [bool],
}

/// The setting, the system preference, and which listeners the page has been asked for.
#[derive(Debug, Clone, Default)]
pub struct ThemeCore {
    current: Theme,
    system: Option<System>,
    system_watched: bool,
    storage_watched: bool,
    language_watched: bool,
}

impl ThemeCore {
    pub fn new() -> Self {
        Self::default()
    }

    /// `getTheme`.
    pub fn theme(&self) -> &Theme {
        &self.current
    }

    /// `getEffectiveTheme`: the system preference under `auto`, otherwise the setting itself.
    /// It is `None` when the setting is `auto` and the system preference is not known yet.
    pub fn effective(&self) -> Option<&str> {
        match self.current {
            Theme::Auto => self.system.map(System::as_str),
            _ => Some(self.current.as_str()),
        }
    }

    /// `init`: read the system preference, take the stored setting, apply it, write the buttons,
    /// bind the ones that are not bound, and ask for the listeners that are not there yet.
    pub fn init(&mut self, input: InitInput<'_>) -> Vec<Op> {
        let mut ops = Vec::new();
        self.system = Some(System::from_light(input.prefers_light.unwrap_or(false)));
        if input.prefers_light.is_some() && !self.system_watched {
            self.system_watched = true;
            ops.push(Op::WatchSystem);
        }
        // `savedTheme || defaultTheme`: an empty text counts as none.
        self.current = match input.saved {
            Some(text) if !text.is_empty() => Theme::from_stored(text),
            _ => input.default.clone(),
        };
        let current = self.current.clone();
        self.apply(&current, &mut ops);
        self.update_buttons(&mut ops);
        for (index, bound) in input.bound.iter().enumerate() {
            if !bound {
                ops.push(Op::Bind(index));
            }
        }
        if !self.storage_watched {
            self.storage_watched = true;
            ops.push(Op::WatchStorage);
        }
        if !self.language_watched {
            self.language_watched = true;
            ops.push(Op::WatchLanguage);
        }
        ops
    }

    /// `setTheme` with a setting that is one of the three words. A [`Theme::Other`] is refused,
    /// as the old script refuses a word that is not in `THEMES`: nothing changes.
    pub fn set_theme(&mut self, theme: Theme) -> Vec<Op> {
        if matches!(theme, Theme::Other(_)) {
            return Vec::new();
        }
        let mut ops = vec![Op::Save(theme.as_str().to_owned())];
        self.current = theme.clone();
        self.apply(&theme, &mut ops);
        self.update_buttons(&mut ops);
        ops
    }

    /// `toggle` and a click on a button: light goes to dark, and every other theme goes to
    /// light. Under `auto` the system preference is the theme that shows, so the toggle goes
    /// against it.
    pub fn toggle(&mut self) -> Vec<Op> {
        let next = if self.effective() == Some("light") {
            Theme::Dark
        } else {
            Theme::Light
        };
        self.set_theme(next)
    }

    /// The media query changed. Under `auto` the new preference is applied, and the event then
    /// names that preference as its `mode`, and not `auto`. The buttons are written either way.
    pub fn system_changed(&mut self, light: bool) -> Vec<Op> {
        let system = System::from_light(light);
        self.system = Some(system);
        let mut ops = Vec::new();
        if self.current == Theme::Auto {
            let mode = Theme::from_stored(system.as_str());
            self.apply(&mode, &mut ops);
        }
        self.update_buttons(&mut ops);
        ops
    }

    /// A `storage` event, from another tab. Only a new value of the setting key that is one of
    /// the three words and differs from the setting counts. It is applied and not saved again.
    pub fn storage_changed(&mut self, key: Option<&str>, new_value: Option<&str>) -> Vec<Op> {
        if key != Some(STORAGE_KEY) {
            return Vec::new();
        }
        let Some(theme) = new_value.and_then(Theme::parse) else {
            return Vec::new();
        };
        if theme == self.current {
            return Vec::new();
        }
        self.current = theme.clone();
        let mut ops = Vec::new();
        self.apply(&theme, &mut ops);
        self.update_buttons(&mut ops);
        ops
    }

    /// `aiia:langchange`: the translation pass wrote its own sentence over the label.
    pub fn language_changed(&self) -> Vec<Op> {
        let mut ops = Vec::new();
        self.update_buttons(&mut ops);
        ops
    }

    /// `applyTheme`.
    fn apply(&self, theme: &Theme, ops: &mut Vec<Op>) {
        let effective = match theme {
            Theme::Auto => self.system.map(System::as_str),
            other => Some(other.as_str()),
        };
        let shown = effective.filter(|word| matches!(*word, "dark" | "light"));
        ops.push(Op::Html(shown.map(str::to_owned)));
        ops.push(Op::Meta(if effective == Some("light") {
            LIGHT_COLOR
        } else {
            DARK_COLOR
        }));
        ops.push(Op::Announce {
            theme: effective.map(str::to_owned),
            mode: theme.as_str().to_owned(),
        });
    }

    /// `updateToggleButton`.
    fn update_buttons(&self, ops: &mut Vec<Op>) {
        ops.push(Op::Buttons {
            light: self.effective() == Some("light"),
            auto: self.current == Theme::Auto,
            label: match self.current {
                Theme::Light => Label::Light,
                Theme::Dark => Label::Dark,
                Theme::Auto | Theme::Other(_) => Label::Auto,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(
        prefers_light: Option<bool>,
        saved: Option<&'a str>,
        default: &'a Theme,
        bound: &'a [bool],
    ) -> InitInput<'a> {
        InitInput {
            prefers_light,
            saved,
            default,
            bound,
        }
    }

    fn applied(ops: &[Op]) -> Vec<(Option<&str>, &str, &str)> {
        let mut out = Vec::new();
        let mut html = None;
        let mut meta = "";
        for op in ops {
            match op {
                Op::Html(value) => html = value.as_deref(),
                Op::Meta(color) => meta = color,
                Op::Announce { mode, .. } => out.push((html, meta, mode.as_str())),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn words_parse_and_any_other_text_is_kept_as_it_stands() {
        for (text, want) in [
            ("auto", Theme::Auto),
            ("light", Theme::Light),
            ("dark", Theme::Dark),
        ] {
            assert_eq!(Theme::parse(text), Some(want.clone()));
            assert_eq!(Theme::from_stored(text), want);
        }
        for text in ["", "foo", "Dark", " light", "system"] {
            assert_eq!(Theme::parse(text), None);
            let kept = Theme::from_stored(text);
            assert_eq!(kept, Theme::Other(text.to_owned()));
            assert_eq!(kept.as_str(), text);
        }
    }

    #[test]
    fn init_applies_the_stored_setting_and_the_default_when_nothing_is_stored() {
        let auto = Theme::Auto;
        let dark = Theme::Dark;
        let cases = [
            // prefers_light, saved, default, setting, data-theme, color
            (Some(true), None, &auto, "auto", Some("light"), LIGHT_COLOR),
            (Some(false), None, &auto, "auto", Some("dark"), DARK_COLOR),
            (None, None, &auto, "auto", Some("dark"), DARK_COLOR),
            (
                Some(true),
                Some("dark"),
                &auto,
                "dark",
                Some("dark"),
                DARK_COLOR,
            ),
            (
                Some(false),
                Some("light"),
                &auto,
                "light",
                Some("light"),
                LIGHT_COLOR,
            ),
            (
                Some(true),
                Some(""),
                &dark,
                "dark",
                Some("dark"),
                DARK_COLOR,
            ),
            (Some(true), None, &dark, "dark", Some("dark"), DARK_COLOR),
            // Not checked: the text is the setting, and nothing is shown for it.
            (Some(true), Some("foo"), &auto, "foo", None, DARK_COLOR),
            (Some(true), Some("Dark"), &auto, "Dark", None, DARK_COLOR),
        ];
        for (light, saved, default, setting, html, color) in cases {
            let mut core = ThemeCore::new();
            let ops = core.init(input(light, saved, default, &[]));
            assert_eq!(core.theme().as_str(), setting, "{light:?} {saved:?}");
            assert_eq!(
                applied(&ops),
                [(html, color, setting)],
                "{light:?} {saved:?}"
            );
        }
    }

    #[test]
    fn init_asks_for_each_listener_once_and_binds_only_the_buttons_that_are_not_bound() {
        let auto = Theme::Auto;
        let mut core = ThemeCore::new();
        let first = core.init(input(Some(true), None, &auto, &[false, true, false]));
        assert_eq!(first.first(), Some(&Op::WatchSystem));
        assert_eq!(
            first.iter().filter(|op| matches!(op, Op::Bind(_))).count(),
            2
        );
        assert!(first.contains(&Op::Bind(0)) && first.contains(&Op::Bind(2)));
        assert_eq!(
            &first[first.len() - 2..],
            [Op::WatchStorage, Op::WatchLanguage]
        );

        let second = core.init(input(Some(true), None, &auto, &[true, true, true]));
        assert!(!second.iter().any(|op| matches!(
            op,
            Op::WatchSystem | Op::WatchStorage | Op::WatchLanguage | Op::Bind(_)
        )));
    }

    #[test]
    fn a_browser_without_a_media_query_is_dark_and_is_not_watched() {
        let auto = Theme::Auto;
        let mut core = ThemeCore::new();
        let ops = core.init(input(None, None, &auto, &[]));
        assert!(!ops.contains(&Op::WatchSystem));
        assert_eq!(core.effective(), Some("dark"));
    }

    #[test]
    fn toggle_goes_against_what_shows_and_saves_the_new_setting() {
        let auto = Theme::Auto;
        for (light, saved, want) in [
            (true, None, Theme::Dark),
            (false, None, Theme::Light),
            (false, Some("light"), Theme::Dark),
            (true, Some("dark"), Theme::Light),
            (true, Some("foo"), Theme::Light),
        ] {
            let mut core = ThemeCore::new();
            core.init(input(Some(light), saved, &auto, &[]));
            let ops = core.toggle();
            assert_eq!(ops[0], Op::Save(want.as_str().to_owned()));
            assert_eq!(core.theme(), &want, "{light} {saved:?}");
        }
    }

    #[test]
    fn a_system_change_under_auto_names_the_preference_as_the_mode() {
        let auto = Theme::Auto;
        let mut core = ThemeCore::new();
        core.init(input(Some(false), None, &auto, &[]));
        let ops = core.system_changed(true);
        assert_eq!(
            ops,
            [
                Op::Html(Some("light".into())),
                Op::Meta(LIGHT_COLOR),
                Op::Announce {
                    theme: Some("light".into()),
                    mode: "light".into()
                },
                Op::Buttons {
                    light: true,
                    auto: true,
                    label: Label::Auto
                },
            ]
        );
        assert_eq!(core.theme(), &Theme::Auto, "the setting stays auto");
    }

    #[test]
    fn a_system_change_under_a_fixed_setting_only_writes_the_buttons() {
        let dark = Theme::Dark;
        let mut core = ThemeCore::new();
        core.init(input(Some(false), Some("dark"), &dark, &[]));
        let ops = core.system_changed(true);
        assert_eq!(
            ops,
            [Op::Buttons {
                light: false,
                auto: false,
                label: Label::Dark
            }]
        );
    }

    #[test]
    fn a_storage_event_counts_only_for_a_new_word_under_the_key() {
        let auto = Theme::Auto;
        let mut core = ThemeCore::new();
        core.init(input(Some(false), None, &auto, &[]));
        for (key, value) in [
            (Some("other"), Some("dark")),
            (None, Some("dark")),
            (Some(STORAGE_KEY), None),
            (Some(STORAGE_KEY), Some("")),
            (Some(STORAGE_KEY), Some("bogus")),
            (Some(STORAGE_KEY), Some("Light")),
            (Some(STORAGE_KEY), Some("auto")),
        ] {
            assert!(
                core.storage_changed(key, value).is_empty(),
                "{key:?} {value:?}"
            );
        }
        let ops = core.storage_changed(Some(STORAGE_KEY), Some("light"));
        assert!(
            !ops.iter().any(|op| matches!(op, Op::Save(_))),
            "not saved again"
        );
        assert_eq!(core.theme(), &Theme::Light);
        assert!(
            core.storage_changed(Some(STORAGE_KEY), Some("light"))
                .is_empty()
        );
    }

    #[test]
    fn set_theme_refuses_text_that_is_not_a_theme() {
        let auto = Theme::Auto;
        let mut core = ThemeCore::new();
        core.init(input(Some(false), None, &auto, &[]));
        assert!(core.set_theme(Theme::Other("foo".into())).is_empty());
        assert_eq!(core.theme(), &Theme::Auto);
    }

    #[test]
    fn the_label_falls_back_to_the_auto_text_when_its_own_is_empty() {
        let texts = |key: &str| match key {
            LABEL_AUTO => "Auto".to_owned(),
            LABEL_LIGHT => "Light".to_owned(),
            _ => String::new(),
        };
        assert_eq!(Label::Auto.text(texts), "Auto");
        assert_eq!(Label::Light.text(texts), "Light");
        assert_eq!(Label::Dark.text(texts), "Auto");
        let echo = |key: &str| key.to_owned();
        assert_eq!(Label::Dark.text(echo), LABEL_DARK);
    }

    #[test]
    fn a_setting_that_is_not_a_theme_shows_the_auto_label_and_no_class() {
        let foo = Theme::Other("foo".into());
        let mut core = ThemeCore::new();
        let ops = core.init(input(Some(true), Some("foo"), &foo, &[]));
        assert!(ops.contains(&Op::Buttons {
            light: false,
            auto: false,
            label: Label::Auto
        }));
        assert_eq!(core.effective(), Some("foo"));
    }
}
