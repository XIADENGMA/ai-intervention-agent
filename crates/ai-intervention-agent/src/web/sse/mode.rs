//! `AIIA_SSE_SCHEMA_VALIDATE`: whether the bus checks each payload against its schema.

use crate::pycompat;

/// The name of the environment variable (`_SSE_SCHEMA_VALIDATE_ENV_VAR`).
pub const ENV_VAR: &str = "AIIA_SSE_SCHEMA_VALIDATE";

/// How the bus treats a payload that breaks its schema. The event is sent in every mode. The
/// mode only decides whether the breach is counted and how loudly it is logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaMode {
    /// Do not check. The default.
    Off,
    /// Count each breach and log it as a warning.
    Warn,
    /// Count each breach and log it as an error.
    Strict,
}

impl SchemaMode {
    /// The name that `stats_snapshot()` reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Warn => "warn",
            Self::Strict => "strict",
        }
    }

    /// `_read_sse_schema_validate_mode()` for the text of the variable. The text is stripped and
    /// lower-cased. Empty and unknown text is `Off`.
    pub fn parse(raw: &str) -> Self {
        match pycompat::strip(raw).to_lowercase().as_str() {
            "warn" => Self::Warn,
            "strict" => Self::Strict,
            _ => Self::Off,
        }
    }

    /// Does the text name a mode? Python warns once, when the bus starts, about text that is
    /// not empty and not a mode, and then falls back to `off`.
    pub fn is_unknown(raw: &str) -> bool {
        let text = pycompat::strip(raw).to_lowercase();
        !text.is_empty() && !matches!(text.as_str(), "off" | "warn" | "strict")
    }

    /// The mode of this process. The bus reads it once, when it is made, like the module of
    /// Python reads it at import. A change of the variable later has no effect.
    pub fn from_env() -> Self {
        let raw = std::env::var(ENV_VAR).unwrap_or_default();
        let lowered = pycompat::strip(&raw).to_lowercase();
        if Self::is_unknown(&raw) {
            tracing::warn!(
                "SSE schema validate: {ENV_VAR}={lowered:?} is not a valid mode (expected one of \
                 [\"off\", \"strict\", \"warn\"]); falling back to \"off\". Set the env var before \
                 process start to take effect."
            );
        }
        let mode = Self::parse(&raw);
        if mode != Self::Off {
            tracing::info!(
                "SSE schema validation enabled at mode={:?} via {ENV_VAR}. Violations will be \
                 logged at level={}; counter exposed as stats_snapshot()['schema_violation_total'].",
                mode.as_str(),
                if mode == Self::Strict {
                    "ERROR"
                } else {
                    "WARNING"
                },
            );
        }
        mode
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_stripped_and_lower_cased() {
        assert_eq!(SchemaMode::parse(""), SchemaMode::Off);
        assert_eq!(SchemaMode::parse("off"), SchemaMode::Off);
        assert_eq!(SchemaMode::parse("  WARN\n"), SchemaMode::Warn);
        assert_eq!(
            SchemaMode::parse("\u{3000}Strict\u{3000}"),
            SchemaMode::Strict
        );
        assert_eq!(SchemaMode::parse("loud"), SchemaMode::Off);
    }

    #[test]
    fn only_text_that_is_no_mode_is_unknown() {
        assert!(!SchemaMode::is_unknown(""));
        assert!(!SchemaMode::is_unknown("   "));
        assert!(!SchemaMode::is_unknown("OFF"));
        assert!(!SchemaMode::is_unknown(" strict "));
        assert!(SchemaMode::is_unknown("loud"));
        assert!(SchemaMode::is_unknown("warning"));
    }
}
