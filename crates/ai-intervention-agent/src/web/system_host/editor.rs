//! Which program opens the config file, and with which arguments.
//!
//! The functions follow `_AUTO_DETECT_EDITORS`, `_detect_default_editor`, `_system_open_command`
//! and the choice that `open_config_file` makes between them. They run no process. The command
//! comes back as a list, and the route hands it to a launcher.

use serde_json::Value;

use super::pathlib;
use super::services::Machine;
use super::which::which;
use crate::config::pyrepr::{py_str, py_truthy};
use crate::pycompat::strip;

/// `_AUTO_DETECT_EDITORS`: the editors that are looked for, in this order, and the arguments
/// that each one gets in front of the file.
pub const AUTO_DETECT_EDITORS: [(&str, &[&str]); 10] = [
    ("cursor", &["--reuse-window"]),
    ("code", &["--reuse-window"]),
    ("code-insiders", &["--reuse-window"]),
    ("windsurf", &["--reuse-window"]),
    ("zed", &[]),
    ("subl", &[]),
    ("mate", &[]),
    ("webstorm", &[]),
    ("pycharm", &[]),
    ("idea", &[]),
];

/// The environment variable that names the editor to use before any search.
pub const OPEN_WITH_VARIABLE: &str = "AI_INTERVENTION_AGENT_OPEN_WITH";

/// `name in _ALLOWED_EDITOR_NAMES`: an editor of the list, or one of the two words for the
/// opener of the system.
pub fn is_allowed_editor_name(name: &str) -> bool {
    name == "system"
        || name == "default"
        || AUTO_DETECT_EDITORS
            .iter()
            .any(|(editor, _)| *editor == name)
}

fn extra_arguments(editor: &str) -> Vec<String> {
    AUTO_DETECT_EDITORS
        .iter()
        .find(|(name, _)| *name == editor)
        .map(|(_, extra)| extra.iter().map(|arg| (*arg).to_owned()).collect())
        .unwrap_or_default()
}

fn find(machine: &Machine<'_>, command: &str) -> Option<String> {
    which(command, None, machine.env, machine.platform, machine.cwd)
}

/// `_detect_default_editor`: the program from `AI_INTERVENTION_AGENT_OPEN_WITH` when the search
/// finds it, else the first of the known editors that the search finds. The answer is the path
/// and the extra arguments, or `None` and no arguments.
pub fn detect_default_editor(machine: &Machine<'_>) -> (Option<String>, Vec<String>) {
    let chosen = machine.env.var(OPEN_WITH_VARIABLE).unwrap_or_default();
    let chosen = strip(&chosen);
    if !chosen.is_empty() {
        if let Some(path) = find(machine, chosen) {
            return (Some(path), Vec::new());
        }
        tracing::warn!("{OPEN_WITH_VARIABLE}={chosen:?} is not found, ignored");
    }
    for (name, extra) in AUTO_DETECT_EDITORS {
        if let Some(path) = find(machine, name) {
            return (
                Some(path),
                extra.iter().map(|arg| (*arg).to_owned()).collect(),
            );
        }
    }
    (None, Vec::new())
}

/// `_system_open_command`: the command that opens `target` with the default application of the
/// system, or `None` when the system has none. The system is told by `sys.platform`: `darwin`
/// uses `open`, a name that starts with `win` uses the command interpreter, and every other
/// system uses `xdg-open` or `gio`.
pub fn system_open_command(machine: &Machine<'_>, target: &str) -> Option<Vec<String>> {
    let platform = machine.sys_platform;
    if platform == "darwin" {
        let opener = find(machine, "open")?;
        return Some(vec![opener, target.to_owned()]);
    }
    if platform.starts_with("win") {
        let interpreter = machine
            .env
            .var("COMSPEC")
            .filter(|text| !text.is_empty())
            .or_else(|| find(machine, "cmd"))?;
        return Some(
            [interpreter.as_str(), "/c", "start", "", target]
                .map(str::to_owned)
                .to_vec(),
        );
    }
    for opener_name in ["xdg-open", "gio"] {
        if let Some(opener) = find(machine, opener_name) {
            return Some(if opener_name == "gio" {
                vec![opener, "open".to_owned(), target.to_owned()]
            } else {
                vec![opener, target.to_owned()]
            });
        }
    }
    None
}

/// What to run, and the name that the route reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub command: Vec<String>,
    /// The file name of the editor, or `system` for the opener of the system.
    pub editor: String,
}

/// `str(payload.get("editor") or "").strip().lower()`.
fn requested_editor(value: Option<&Value>) -> String {
    let text = match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) if py_truthy(other) => py_str(other),
        _ => String::new(),
    };
    strip(&text).to_lowercase()
}

/// The choice that `open_config_file` makes. `requested` is the `editor` of the body. A name
/// outside the list is ignored. `system` and `default` skip the editors. Another name is looked
/// up, and when it is not found the search for any editor takes its place. With no editor the
/// system opener is used. `None` means that nothing can open the file.
pub fn plan_launch(
    machine: &Machine<'_>,
    requested: Option<&Value>,
    target: &str,
) -> Option<LaunchPlan> {
    let mut choice = requested_editor(requested);
    if !choice.is_empty() && !is_allowed_editor_name(&choice) {
        tracing::warn!("open-config-file got an unknown editor {choice:?}, ignored");
        choice.clear();
    }
    let wants_system = choice == "system" || choice == "default";

    let mut editor_path: Option<String> = None;
    let mut extra: Vec<String> = Vec::new();
    if !wants_system && !choice.is_empty() {
        editor_path = find(machine, &choice);
        if editor_path.is_some() {
            extra = extra_arguments(&choice);
        } else {
            tracing::info!("the editor {choice:?} is not on the PATH, searching for another");
        }
    }
    if editor_path.is_none() && !wants_system {
        (editor_path, extra) = detect_default_editor(machine);
    }

    if let Some(path) = editor_path {
        let editor = pathlib::name(&path, machine.platform).to_owned();
        let mut command = vec![path];
        command.extend(extra);
        command.push(target.to_owned());
        return Some(LaunchPlan { command, editor });
    }
    system_open_command(machine, target).map(|command| LaunchPlan {
        command,
        editor: "system".to_owned(),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use serde_json::json;

    use super::*;
    use crate::config::env::MapEnv;
    use crate::config::paths::Platform;

    /// A directory with the named programs in it.
    fn bin(names: &[&str]) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("temp dir");
        for name in names {
            let path = dir.path().join(name);
            fs::write(&path, "#!/bin/sh\n").expect("write");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("mode");
        }
        let text = dir.path().to_string_lossy().into_owned();
        (dir, text)
    }

    fn machine<'a>(env: &'a MapEnv, sys_platform: &'a str) -> Machine<'a> {
        Machine {
            env,
            platform: Platform::Linux,
            sys_platform,
            cwd: None,
        }
    }

    #[test]
    fn the_editors_are_tried_in_the_order_of_the_list() {
        let (_dir, path) = bin(&["code", "zed", "cursor"]);
        let env = MapEnv::new([("PATH", path.as_str())]);
        let (found, extra) = detect_default_editor(&machine(&env, "linux"));
        assert_eq!(found, Some(format!("{path}/cursor")));
        assert_eq!(extra, vec!["--reuse-window".to_owned()]);
    }

    #[test]
    fn the_variable_comes_before_the_search_and_a_miss_falls_through() {
        let (_dir, path) = bin(&["cursor", "mine"]);
        let env = MapEnv::new([("PATH", path.as_str()), (OPEN_WITH_VARIABLE, " mine ")]);
        let (found, extra) = detect_default_editor(&machine(&env, "linux"));
        assert_eq!(found, Some(format!("{path}/mine")));
        assert!(extra.is_empty());
        let missing = MapEnv::new([("PATH", path.as_str()), (OPEN_WITH_VARIABLE, "absent")]);
        let (found, _) = detect_default_editor(&machine(&missing, "linux"));
        assert_eq!(found, Some(format!("{path}/cursor")));
    }

    #[test]
    fn the_open_command_depends_on_the_platform_name() {
        let (_dir, path) = bin(&["open", "xdg-open", "gio", "cmd"]);
        let env = MapEnv::new([("PATH", path.as_str())]);
        let open = |platform: &str| system_open_command(&machine(&env, platform), "/t");
        assert_eq!(
            open("darwin"),
            Some(vec![format!("{path}/open"), "/t".into()])
        );
        assert_eq!(
            open("win32"),
            Some(vec![
                format!("{path}/cmd"),
                "/c".into(),
                "start".into(),
                String::new(),
                "/t".into()
            ])
        );
        assert_eq!(
            open("linux"),
            Some(vec![format!("{path}/xdg-open"), "/t".into()])
        );
        // `cygwin` does not start with `win`.
        assert_eq!(
            open("cygwin"),
            Some(vec![format!("{path}/xdg-open"), "/t".into()])
        );
        let comspec = MapEnv::new([("PATH", path.as_str()), ("COMSPEC", "C:\\cmd.exe")]);
        assert_eq!(
            system_open_command(&machine(&comspec, "win32"), "/t").map(|c| c[0].clone()),
            Some("C:\\cmd.exe".to_owned())
        );
    }

    #[test]
    fn gio_gets_the_word_open_and_darwin_never_falls_back() {
        let (_dir, path) = bin(&["gio"]);
        let env = MapEnv::new([("PATH", path.as_str())]);
        assert_eq!(
            system_open_command(&machine(&env, "linux"), "/t"),
            Some(vec![format!("{path}/gio"), "open".into(), "/t".into()])
        );
        assert_eq!(system_open_command(&machine(&env, "darwin"), "/t"), None);
    }

    #[test]
    fn the_plan_follows_the_choice_of_the_body() {
        let (_dir, path) = bin(&["cursor", "zed", "xdg-open"]);
        let env = MapEnv::new([("PATH", path.as_str())]);
        let machine = machine(&env, "linux");
        let plan = |editor: Option<Value>| plan_launch(&machine, editor.as_ref(), "/t");

        let default = plan(None).expect("a plan");
        assert_eq!(default.editor, "cursor");
        assert_eq!(
            default.command,
            vec![
                format!("{path}/cursor"),
                "--reuse-window".into(),
                "/t".into()
            ]
        );
        // An unknown name, or one that is no string, is ignored.
        assert_eq!(plan(Some(json!("notepad++"))), Some(default.clone()));
        assert_eq!(plan(Some(json!(["cursor"]))), Some(default.clone()));
        // The name is stripped and lowered.
        assert_eq!(
            plan(Some(json!("  ZED "))).map(|p| p.editor),
            Some("zed".into())
        );
        // An editor of the list that is not installed gives way to the search.
        assert_eq!(plan(Some(json!("code"))), Some(default));
        // `system` skips the editors.
        let system = plan(Some(json!("system"))).expect("a plan");
        assert_eq!(system.editor, "system");
        assert_eq!(
            system.command,
            vec![format!("{path}/xdg-open"), "/t".into()]
        );
        assert_eq!(plan(Some(json!("default"))), Some(system));
    }

    #[test]
    fn nothing_to_open_the_file_with_is_none() {
        let env = MapEnv::new([("PATH", "/nonexistent")]);
        assert_eq!(plan_launch(&machine(&env, "linux"), None, "/t"), None);
    }
}
