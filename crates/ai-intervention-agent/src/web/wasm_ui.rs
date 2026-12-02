//! The switch that makes the server serve the WebAssembly page.
//!
//! `AIIA_WASM_UI` turns it on. The server reads the variable once, when it starts, and the answer
//! stays in the state until the process ends. A server that is asked for the page needs the build
//! that `cargo xtask build-ui` makes, so a missing or half-made build stops the start.
//!
//! The Python server has no such switch. The flag is not a key of `config.toml` either, because it
//! only lives until the old scripts go, and a key would become part of the file format.

use std::sync::Arc;

use crate::assets::wasm::{Build, BuildError};
use crate::config::env::{Env, ProcessEnv};
use crate::pycompat;

/// The variable that turns the page on.
pub const ENV_WASM_UI: &str = "AIIA_WASM_UI";

/// `1`, `true`, `yes` or `on` in any case, with the blanks around the word cut off, as
/// `_is_swagger_enabled_via_env` reads its switch. Any other value, and no value, is off.
pub fn flag_is_on(env: &dyn Env) -> bool {
    env.var(ENV_WASM_UI).is_some_and(|raw| {
        matches!(
            pycompat::strip(&raw).to_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// The flag is on and the build cannot be served. The text of the error is what the server
/// prints when it stops.
#[derive(Debug, thiserror::Error)]
#[error("AIIA_WASM_UI asks for the WebAssembly page, but {0}")]
pub struct StartError(BuildError);

impl From<BuildError> for StartError {
    fn from(error: BuildError) -> Self {
        Self(error)
    }
}

/// Whether the server serves the WebAssembly page, and the build that it serves. It is a field
/// of [`WebSettings`](super::state::WebSettings), so every handler reaches it through the state.
#[derive(Debug, Clone, Default)]
pub struct WasmUi {
    build: Option<Arc<Build>>,
}

impl WasmUi {
    /// The page of the Python server, with its project scripts.
    pub fn off() -> Self {
        Self::default()
    }

    /// The WebAssembly page, from this build.
    pub fn with_build(build: Build) -> Self {
        Self {
            build: Some(Arc::new(build)),
        }
    }

    /// The setting of the environment of this process. The caller reads it once, at start.
    pub fn from_process_env() -> Result<Self, StartError> {
        Self::from_env(&ProcessEnv)
    }

    /// The setting of `env`, with the build that the binary embeds.
    pub fn from_env(env: &dyn Env) -> Result<Self, StartError> {
        Self::from_env_with(env, Build::embedded)
    }

    /// Like [`from_env`](Self::from_env), with the build chosen by the caller. A flag that is off
    /// never calls `load`.
    pub fn from_env_with(
        env: &dyn Env,
        load: impl FnOnce() -> Result<Build, BuildError>,
    ) -> Result<Self, StartError> {
        if !flag_is_on(env) {
            return Ok(Self::off());
        }
        Ok(Self::with_build(load()?))
    }

    pub fn is_on(&self) -> bool {
        self.build.is_some()
    }

    /// The build to serve, or `None` when the flag is off.
    pub fn build(&self) -> Option<&Build> {
        self.build.as_deref()
    }

    /// The value that the page puts in `?v=`, or `None` when the flag is off.
    pub fn version(&self) -> Option<&str> {
        self.build().map(Build::version)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::assets::wasm::sample;
    use crate::config::env::MapEnv;

    fn env(value: &str) -> MapEnv {
        MapEnv::new([(ENV_WASM_UI, value)])
    }

    #[test]
    fn four_words_turn_the_page_on_in_any_case() {
        for word in [
            "1",
            "true",
            "True",
            "TRUE",
            "yes",
            "Yes",
            "YES",
            "on",
            "On",
            "ON",
            " on ",
            "\ttrue\n",
            "\u{a0}1\u{3000}",
        ] {
            assert!(flag_is_on(&env(word)), "{word:?}");
        }
    }

    #[test]
    fn every_other_value_and_no_value_leave_it_off() {
        for word in [
            "",
            " ",
            "0",
            "false",
            "no",
            "off",
            "2",
            "10",
            "enabled",
            "onn",
            "yes please",
            "y",
            "t",
            "-1",
            "on off",
        ] {
            assert!(!flag_is_on(&env(word)), "{word:?}");
        }
        assert!(!flag_is_on(&MapEnv::default()));
        assert!(!flag_is_on(&MapEnv::new([("AIIA_WASM_UI_", "1")])));
    }

    #[test]
    fn a_flag_that_is_off_does_not_look_for_a_build() {
        let asked = Cell::new(false);
        let ui = WasmUi::from_env_with(&env("0"), || {
            asked.set(true);
            Ok(sample::build())
        })
        .expect("off never fails");
        assert!(!ui.is_on());
        assert!(ui.build().is_none());
        assert!(ui.version().is_none());
        assert!(!asked.get());
    }

    #[test]
    fn a_flag_that_is_on_keeps_the_build_and_its_version() {
        let ui = WasmUi::from_env_with(&env("on"), || Ok(sample::build())).expect("a build");
        assert!(ui.is_on());
        assert_eq!(ui.version(), Some(sample::VERSION));
        assert!(ui.build().is_some());
        let copy = ui.clone();
        assert_eq!(copy.version(), Some(sample::VERSION));
    }

    #[test]
    fn a_flag_that_is_on_without_a_build_stops_the_start_and_says_what_to_run() {
        let error = WasmUi::from_env_with(&env("1"), || Build::load(&|_| None))
            .expect_err("no manifest, no start");
        let text = error.to_string();
        assert!(text.contains("run cargo xtask build-ui"), "{text}");
        assert!(text.contains("AIIA_WASM_UI"), "{text}");
        assert!(text.contains("manifest.json"), "{text}");
    }

    #[test]
    fn the_embedded_build_decides_a_start_with_the_flag_on() {
        match WasmUi::from_env(&env("yes")) {
            Ok(ui) => assert!(ui.is_on()),
            Err(error) => assert!(error.to_string().contains("run cargo xtask build-ui")),
        }
        assert!(!WasmUi::from_env(&env("no")).expect("off").is_on());
    }
}
