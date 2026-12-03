//! The browser's `Intl`, as the two traits of [`aiia_ui_core::intl`].
//!
//! The translator asks it for plural categories, and the byte counter asks it for numbers. One
//! type answers both, so the page has one place that calls `Intl`.

use aiia_ui_core::intl::{NumberFormat, PluralCategory, PluralRules};
use aiia_ui_web::{number_format, plural_rules};

/// `Intl.PluralRules` and `Intl.NumberFormat` of the browser. A browser that has no `Intl`, or
/// refuses a language, answers `None`, and the caller takes the plain rule.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebIntl;

impl PluralRules for WebIntl {
    fn select(&self, lang: &str, ordinal: bool, n: f64) -> Option<PluralCategory> {
        PluralCategory::from_name(&plural_rules::select(lang, ordinal, n)?)
    }
}

impl NumberFormat for WebIntl {
    fn format(&self, lang: Option<&str>, n: f64) -> Option<String> {
        number_format::format(lang, n)
    }
}
