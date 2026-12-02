//! The two services of the browser's `Intl` that the pure logic needs, as traits.
//!
//! `Intl.PluralRules` and `Intl.NumberFormat` carry the CLDR data of every language, and no pure
//! Rust code should copy it. The page code asks them through these traits. The web crate answers
//! with `js_sys::Intl`. A test answers with the tables that the recorders wrote from Node.
//!
//! A `None` answer means what a missing or throwing `Intl` means in the old code: the caller falls
//! back to the plain rule.

/// A CLDR plural category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralCategory {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

impl PluralCategory {
    /// The name that `Intl.PluralRules.select` returns and that a message uses as an option key.
    pub fn as_str(self) -> &'static str {
        match self {
            PluralCategory::Zero => "zero",
            PluralCategory::One => "one",
            PluralCategory::Two => "two",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
            PluralCategory::Other => "other",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "zero" => PluralCategory::Zero,
            "one" => PluralCategory::One,
            "two" => PluralCategory::Two,
            "few" => PluralCategory::Few,
            "many" => PluralCategory::Many,
            "other" => PluralCategory::Other,
            _ => return None,
        })
    }
}

/// `new Intl.PluralRules(lang, { type }).select(n)`.
pub trait PluralRules {
    /// The category of `n` in `lang`, cardinal or ordinal. `None` when `Intl.PluralRules` is
    /// missing or throws for this language.
    fn select(&self, lang: &str, ordinal: bool, n: f64) -> Option<PluralCategory>;
}

/// `new Intl.NumberFormat(lang).format(n)`.
pub trait NumberFormat {
    /// `n` as the language writes it. `lang` is `None` for the default locale of the browser.
    /// `None` when `Intl.NumberFormat` is missing or throws.
    fn format(&self, lang: Option<&str>, n: f64) -> Option<String>;
}

/// A browser without `Intl`: every answer is `None`, so every caller takes its plain fallback.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoIntl;

impl PluralRules for NoIntl {
    fn select(&self, _lang: &str, _ordinal: bool, _n: f64) -> Option<PluralCategory> {
        None
    }
}

impl NumberFormat for NoIntl {
    fn format(&self, _lang: Option<&str>, _n: f64) -> Option<String> {
        None
    }
}
