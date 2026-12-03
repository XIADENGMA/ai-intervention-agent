//! Whether this process runs in an SSH session or in WSL. Port of `remote_environment.py`.
//!
//! Only the start banner of the Web UI asks. A person who started the server over SSH, on the
//! loopback address, cannot open its URL on the local machine, and the banner tells them how to
//! get there.

use std::path::Path;

use crate::config::env::Env;
use crate::pycompat::strip;

/// `_PROC_VERSION_PATH`: where Linux names its kernel. WSL1 and some builds of WSL2 have
/// "Microsoft" in it and set no variable.
pub const PROC_VERSION_PATH: &str = "/proc/version";

/// `RemoteEnvironment`. A source says what gave the flag away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEnvironment {
    pub is_ssh: bool,
    pub is_wsl: bool,
    pub ssh_source: Option<String>,
    pub wsl_source: Option<String>,
}

/// The first of `names` that holds more than white space. Some hardened `sshd` setups export the
/// variable empty, and that says nothing.
fn first_set(env: &dyn Env, names: &[&str]) -> Option<String> {
    names
        .iter()
        .find(|name| env.var(name).is_some_and(|value| !strip(&value).is_empty()))
        .map(|name| (*name).to_owned())
}

/// The path, when the file there names a Microsoft kernel. A file that cannot be read, or is not
/// UTF-8, says nothing, as in Python.
fn names_microsoft(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    text.to_lowercase()
        .contains("microsoft")
        .then(|| path.to_string_lossy().into_owned())
}

/// `detect_remote_environment`. `proc_version` is [`PROC_VERSION_PATH`] outside of tests.
pub fn detect_remote_environment(env: &dyn Env, proc_version: &Path) -> RemoteEnvironment {
    let ssh_source = first_set(env, &["SSH_CONNECTION", "SSH_CLIENT"]);
    let wsl_source = first_set(env, &["WSL_DISTRO_NAME", "WSL_INTEROP"])
        .or_else(|| names_microsoft(proc_version));
    RemoteEnvironment {
        is_ssh: ssh_source.is_some(),
        is_wsl: wsl_source.is_some(),
        ssh_source,
        wsl_source,
    }
}
