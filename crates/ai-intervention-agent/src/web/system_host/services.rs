//! The parts of the machine that the host routes touch, gathered so that a test can replace them:
//! the environment, the working directory, the place of the default config template, the editor
//! launcher and the network cards.
//!
//! The router uses [`HostServices::system`]. A test puts its own value into the request
//! extensions, on the outside of the app, and the routes read it from there.

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use super::launch::{EditorLauncher, ProcessLauncher};
use crate::config::env::{Env, ProcessEnv};
use crate::config::paths::{PathContext, Platform, find_default_config_template};
use crate::service::mdns::network::{NetworkProbe, SystemNetwork};

/// Where the default config template is, or `None` when it is not on disk.
pub type TemplateLookup = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

/// The machine as the routes see it. Cheap to clone.
#[derive(Clone)]
pub struct HostServices {
    /// The environment: `PATH`, `HOME`, `COMSPEC` and `AI_INTERVENTION_AGENT_OPEN_WITH`.
    pub env: Arc<dyn Env + Send + Sync>,
    /// The rules for paths and for `which`.
    pub platform: Platform,
    /// `sys.platform`: `darwin`, `linux`, `win32` and so on.
    pub sys_platform: String,
    /// The working directory that relative paths start from. `None` is the working directory of
    /// the process, read when a request needs it.
    pub cwd: Option<PathBuf>,
    /// `find_default_config_template()`.
    pub template: TemplateLookup,
    pub launcher: Arc<dyn EditorLauncher>,
    pub network: Arc<dyn NetworkProbe>,
}

/// `sys.platform` for the system this program was built for.
fn sys_platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

impl HostServices {
    /// The real machine.
    pub fn system() -> Self {
        static SYSTEM: OnceLock<HostServices> = OnceLock::new();
        SYSTEM
            .get_or_init(|| Self {
                env: Arc::new(ProcessEnv),
                platform: Platform::current(),
                sys_platform: sys_platform_name().to_owned(),
                cwd: None,
                template: Arc::new(|| find_default_config_template(&PathContext::process())),
                launcher: Arc::new(ProcessLauncher),
                network: Arc::new(SystemNetwork),
            })
            .clone()
    }

    /// The working directory for a path that is not absolute. `None` when there is none.
    pub fn working_directory(&self) -> Option<PathBuf> {
        self.cwd.clone().or_else(|| std::env::current_dir().ok())
    }

    /// A borrowed view for the pure helpers.
    pub fn machine<'a>(&'a self, cwd: Option<&'a Path>) -> Machine<'a> {
        Machine {
            env: self.env.as_ref(),
            platform: self.platform,
            sys_platform: &self.sys_platform,
            cwd,
        }
    }
}

/// What the pure helpers read from the machine.
#[derive(Clone, Copy)]
pub struct Machine<'a> {
    pub env: &'a dyn Env,
    pub platform: Platform,
    /// `sys.platform`.
    pub sys_platform: &'a str,
    /// The working directory, or `None` when it no longer exists.
    pub cwd: Option<&'a Path>,
}

/// The extractor of the routes: the services that a test put into the request, or the real
/// machine.
pub struct Services(pub HostServices);

impl<S: Send + Sync> FromRequestParts<S> for Services {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(
            parts
                .extensions
                .get::<HostServices>()
                .cloned()
                .unwrap_or_else(HostServices::system),
        ))
    }
}
