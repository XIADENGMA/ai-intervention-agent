//! The WebAssembly page that the server serves.
//!
//! `GET /` answers with the page that loads the build of `cargo xtask build-ui`, and the three
//! files of the build come from `/static/js/wasm/`. The server reads the build once, when it
//! starts, and keeps it in the state until the process ends.
//!
//! A binary that holds no build, or a half-made one, still starts. `GET /` then answers a plain
//! page that says what to run, and the three files answer 404 like any other unknown name. The
//! API does not need the page, so a server in that state is still a working Web UI for the MCP
//! process and for the extension.
//!
//! The Python server had no such page. Until the cutover a switch (`AIIA_WASM_UI`) chose between
//! the old page and this one. The old page is gone, so there is no switch.

use std::sync::Arc;

use crate::assets::routing::escape_html;
use crate::assets::wasm::{Build, BuildError};

/// What a [`WasmUi`] says when nothing has loaded a build into it.
const NOT_LOADED: &str = "no build was loaded: run cargo xtask build-ui and build the server again";

/// The build that the server serves, or the reason that it has none. It is a field of
/// [`WebSettings`](super::state::WebSettings), so every handler reaches it through the state.
#[derive(Debug, Clone)]
pub struct WasmUi {
    build: Result<Arc<Build>, Arc<str>>,
}

impl Default for WasmUi {
    /// A state that has loaded no build. [`WasmUi::embedded`] loads the one in the binary.
    fn default() -> Self {
        Self::missing(NOT_LOADED)
    }
}

impl WasmUi {
    /// A server that serves this build.
    pub fn with_build(build: Build) -> Self {
        Self {
            build: Ok(Arc::new(build)),
        }
    }

    /// A server that has no build. `problem` says why, and the plain page shows it.
    pub fn missing(problem: impl AsRef<str>) -> Self {
        Self {
            build: Err(Arc::from(problem.as_ref())),
        }
    }

    /// The build that the binary embeds, or the reason that it cannot be served.
    pub fn embedded() -> Self {
        Self::from_load(Build::embedded)
    }

    /// Like [`embedded`](Self::embedded), with the build chosen by the caller.
    pub fn from_load(load: impl FnOnce() -> Result<Build, BuildError>) -> Self {
        match load() {
            Ok(build) => Self::with_build(build),
            Err(error) => Self::missing(error.to_string()),
        }
    }

    /// The build to serve, or `None` when there is none.
    pub fn build(&self) -> Option<&Build> {
        self.build.as_deref().ok()
    }

    /// The value that the page puts in `?v=`, or `None` when there is no build.
    pub fn version(&self) -> Option<&str> {
        self.build().map(Build::version)
    }

    /// Why there is no build, or `None` when there is one.
    pub fn problem(&self) -> Option<&str> {
        self.build.as_ref().err().map(|problem| &**problem)
    }
}

/// The page that `GET /` answers when there is no build: what is wrong and what to run. It holds
/// no script, so the page needs nothing from the CSP.
pub fn missing_page(problem: &str) -> String {
    format!(
        "<!doctype html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <title>AI Intervention Agent: the page is not built</title>\n\
         </head>\n\
         <body>\n\
         <h1>The page is not built</h1>\n\
         <p>This server holds no build of the page. The API works.</p>\n\
         <p>Run <code>cargo xtask build-ui</code>, then build the server again with \
         <code>cargo build -p ai-intervention-agent</code>.</p>\n\
         <pre>{}</pre>\n\
         </body>\n\
         </html>\n",
        escape_html(problem)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::wasm::sample;

    #[test]
    fn a_state_that_loaded_nothing_has_no_build_and_says_what_to_run() {
        let ui = WasmUi::default();
        assert!(ui.build().is_none());
        assert!(ui.version().is_none());
        let problem = ui.problem().expect("a reason");
        assert!(problem.contains("run cargo xtask build-ui"), "{problem}");
    }

    #[test]
    fn a_build_keeps_its_version_and_has_no_problem() {
        let ui = WasmUi::from_load(|| Ok(sample::build()));
        assert_eq!(ui.version(), Some(sample::VERSION));
        assert!(ui.build().is_some());
        assert!(ui.problem().is_none());
        let copy = ui.clone();
        assert_eq!(copy.version(), Some(sample::VERSION));
    }

    #[test]
    fn a_build_that_cannot_be_loaded_becomes_a_reason_and_not_a_stop() {
        let ui = WasmUi::from_load(|| Build::load(&|_| None));
        assert!(ui.build().is_none());
        let problem = ui.problem().expect("a reason");
        assert!(problem.contains("run cargo xtask build-ui"), "{problem}");
        assert!(problem.contains("manifest.json"), "{problem}");
    }

    #[test]
    fn the_embedded_build_decides_what_the_binary_serves() {
        let ui = WasmUi::embedded();
        assert_eq!(ui.build().is_some(), Build::embedded().is_ok());
        assert_eq!(ui.problem().is_some(), Build::embedded().is_err());
    }

    #[test]
    fn the_plain_page_says_what_to_run_and_holds_no_script() {
        let page = missing_page("the folder assets/wasm has no <manifest.json> & more");
        assert!(page.starts_with("<!doctype html>\n"));
        assert!(page.contains("<code>cargo xtask build-ui</code>"));
        assert!(page.contains("<code>cargo build -p ai-intervention-agent</code>"));
        assert!(page.contains("&lt;manifest.json&gt; &amp; more"));
        assert!(!page.contains("<script"));
        assert!(!page.contains("/static/js/wasm/"));
    }
}
