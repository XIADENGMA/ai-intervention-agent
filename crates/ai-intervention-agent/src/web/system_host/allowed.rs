//! `_resolve_allowed_paths`: the config files that `open-config-file` may open.

use std::path::Path;

use super::pathlib;
use super::services::Machine;

/// The config file that the manager uses, then the default template, each as `Path.resolve()`
/// gives it, with no path twice. A path that cannot be resolved is left out and logged.
///
/// The first entry is the file that the route opens when the body names none.
pub fn resolve_allowed_paths(
    machine: &Machine<'_>,
    config_file: Option<&Path>,
    template: Option<&Path>,
) -> Vec<String> {
    let mut allowed: Vec<String> = Vec::new();
    for (what, path) in [("config file", config_file), ("config template", template)] {
        let Some(path) = path else { continue };
        match pathlib::resolve(&path.to_string_lossy(), machine.cwd, machine.platform) {
            Ok(resolved) if !allowed.contains(&resolved) => allowed.push(resolved),
            Ok(_) => {}
            Err(error) => tracing::warn!("cannot resolve the path of the {what}: {error}"),
        }
    }
    allowed
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::config::env::MapEnv;
    use crate::config::paths::Platform;

    #[test]
    fn the_config_file_comes_first_and_a_twin_is_dropped() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("root");
        fs::write(root.join("config.toml"), "").expect("write");
        symlink(root.join("config.toml"), root.join("link.toml")).expect("link");
        fs::write(root.join("template"), "").expect("write");
        let env = MapEnv::default();
        let machine = Machine {
            env: &env,
            platform: Platform::Linux,
            sys_platform: "linux",
            cwd: Some(&root),
        };
        let base = root.to_string_lossy();
        let allowed = resolve_allowed_paths(
            &machine,
            Some(&root.join("link.toml")),
            Some(&root.join("template")),
        );
        assert_eq!(
            allowed,
            vec![format!("{base}/config.toml"), format!("{base}/template")]
        );
        let twin = resolve_allowed_paths(
            &machine,
            Some(&root.join("config.toml")),
            Some(&root.join("link.toml")),
        );
        assert_eq!(twin, vec![format!("{base}/config.toml")]);
        assert!(resolve_allowed_paths(&machine, None, None).is_empty());
    }
}
