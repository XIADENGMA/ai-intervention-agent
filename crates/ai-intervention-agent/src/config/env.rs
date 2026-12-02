//! The process environment, as a trait so that tests can set it, and the overrides of the Web UI
//! settings that environment variables give.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::pyint::parse_int;
use super::pyrepr::repr_text;
use crate::pycompat::strip;

pub const ENV_WEB_UI_HOST: &str = "AI_INTERVENTION_AGENT_WEB_UI_HOST";
pub const ENV_WEB_UI_PORT: &str = "AI_INTERVENTION_AGENT_WEB_UI_PORT";
pub const ENV_WEB_UI_LANGUAGE: &str = "AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE";
/// The variable that names the config file. See [`super::paths::find_config_file`].
pub const ENV_CONFIG_FILE: &str = "AI_INTERVENTION_AGENT_CONFIG_FILE";

/// Environment variables, read by name.
pub trait Env {
    /// The value of `name`, or `None` when it is not set. An empty value is a value.
    fn var(&self, name: &str) -> Option<String>;
}

/// A function from a name to a value is an environment too. The MCP process holds its lookup as
/// a closure, and tests build one in a line.
impl<F> Env for F
where
    F: Fn(&str) -> Option<String>,
{
    fn var(&self, name: &str) -> Option<String> {
        self(name)
    }
}

/// The environment of this process.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessEnv;

impl Env for ProcessEnv {
    fn var(&self, name: &str) -> Option<String> {
        if name.is_empty() || name.contains(['=', '\0']) {
            return None;
        }
        std::env::var_os(name).map(|value| value.to_string_lossy().into_owned())
    }
}

/// A fixed set of variables, for tests and for callers that build a configuration without the
/// real environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapEnv(pub BTreeMap<String, String>);

impl MapEnv {
    pub fn new<const N: usize>(pairs: [(&str, &str); N]) -> Self {
        Self(
            pairs
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
        )
    }
}

impl Env for MapEnv {
    fn var(&self, name: &str) -> Option<String> {
        self.0.get(name).cloned()
    }
}

/// A non-empty string from the environment. Not set or only white space is `None`.
pub fn coerce_env_str(env: &dyn Env, name: &str) -> Option<String> {
    let raw = env.var(name)?;
    let stripped = strip(&raw);
    (!stripped.is_empty()).then(|| stripped.to_owned())
}

/// An integer from the environment, within `lo..=hi`. Not set, not a number and out of range
/// all give `None`, and the last two log the warning of `_coerce_env_int` so that an operator can
/// find the reason in the log.
pub fn coerce_env_int(env: &dyn Env, name: &str, lo: i64, hi: i64) -> Option<i64> {
    let raw = coerce_env_str(env, name)?;
    let Some(value) = parse_int(&raw) else {
        tracing::warn!(
            "环境变量 {name}={} 不是合法整数，已忽略（改用 config.toml 的值）",
            repr_text(&raw)
        );
        return None;
    };
    match i64::try_from(value) {
        Ok(number) if (lo..=hi).contains(&number) => Some(number),
        _ => {
            tracing::warn!("环境变量 {name}={value} 超出合法范围 [{lo}, {hi}]，已忽略");
            None
        }
    }
}

/// The `AI_INTERVENTION_AGENT_WEB_UI_*` variables that are set to something, stripped, in the
/// order host, port, language. This is the `env_overrides` of `--print-config`. It does not
/// check the values.
pub fn active_web_ui_overrides(env: &dyn Env) -> Map<String, Value> {
    let mut active = Map::new();
    for name in [ENV_WEB_UI_HOST, ENV_WEB_UI_PORT, ENV_WEB_UI_LANGUAGE] {
        if let Some(value) = coerce_env_str(env, name) {
            active.insert(name.to_owned(), Value::String(value));
        }
    }
    active
}
