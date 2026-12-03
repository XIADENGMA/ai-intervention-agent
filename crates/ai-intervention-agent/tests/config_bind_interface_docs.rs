//! The guides, the template and the help say that the Web UI listens on loopback by default.
//!
//! Locks group E (`TestTheGuidesSayTheNewDefault`) of
//! `tests/test_bind_interface_defaults_to_loopback_r918.py`. An older default listened on every
//! interface, and the documents said so. A reader who follows an old sentence would open the Web
//! UI to the local network without knowing. The test reads the files of the repository, so a
//! sentence that goes back to the old default fails here.
//!
//! The last case of Python reads the help of `scripts/manual_test.py`. That script is replaced by
//! `ai-intervention-agent web` (`docs/rust-rewrite/cutover/files.tsv`), whose `--host` flag has
//! the same help. The test runs the program and reads the help it prints.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use regex::Regex;

const TEMPLATE: &str = include_str!("../../../config.toml.default");
const ENV_HOST: &str = "AI_INTERVENTION_AGENT_WEB_UI_HOST";
const LOOPBACK: &str = "127.0.0.1";
const WILDCARD: &str = "0.0.0.0";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    let path = repository().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The guides that state a default: the readmes and every page of `docs/` except the history of
/// the contributors and the performance audit.
fn guides() -> Vec<String> {
    let mut names = vec!["README.md".to_owned(), "README.zh-CN.md".to_owned()];
    let mut pages: Vec<String> = fs::read_dir(repository().join("docs"))
        .expect("read docs")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| {
            name.ends_with(".md")
                && !name.starts_with("contributor-guide")
                && !name.starts_with("perf-audit")
        })
        .collect();
    pages.sort();
    names.extend(pages.into_iter().map(|name| format!("docs/{name}")));
    names
}

const STALE_DEFAULT: [&str; 8] = [
    r"default `0\.0\.0\.0`",
    r#"default "0\.0\.0\.0""#,
    r"默认 `0\.0\.0\.0`",
    r#"默认 "0\.0\.0\.0""#,
    r"(default|默认) 0\.0\.0\.0",
    r"listens on all interfaces unless",
    r"默认监听所有网卡",
    r"Web UI 默认监听所有",
];

/// The one line of the page that starts with `prefix`.
fn row(relative: &str, prefix: &str) -> String {
    let rows: Vec<String> = read(relative)
        .split('\n')
        .filter(|line| line.starts_with(prefix))
        .map(str::to_owned)
        .collect();
    assert_eq!(rows.len(), 1, "{relative}: {prefix}: {} rows", rows.len());
    rows[0].clone()
}

/// The text from `heading` to the next second-level heading.
fn section(relative: &str, heading: &str) -> String {
    let text = read(relative);
    let start = text
        .find(&format!("\n{heading}\n"))
        .unwrap_or_else(|| panic!("{relative} has no {heading}"));
    let end = text[start + 1..]
        .find("\n## ")
        .map_or(text.len(), |at| start + 1 + at);
    text[start..end].to_owned()
}

/// `test_the_host_selection_rule_and_the_rows_give_it` for the English and the Chinese page.
#[test]
fn the_host_selection_rule_and_the_rows_give_it() {
    for (name, rule_start, default_words) in [
        (
            "docs/configuration.md",
            "- The MCP server starts the Web UI on the env var",
            "(default `127.0.0.1`",
        ),
        (
            "docs/configuration.zh-CN.md",
            "- MCP 服务端启动 Web UI 时的监听地址：",
            "（默认 `127.0.0.1`",
        ),
    ] {
        assert!(row(name, rule_start).contains(default_words), "{name}");
        assert!(row(name, "| `host`").contains(default_words), "{name}");
        let bind = row(name, "| `bind_interface`");
        let cells: Vec<&str> = bind.split('|').map(str::trim).collect();
        assert_eq!(cells[3], format!("`{LOOPBACK}`"), "{name}");
    }
}

/// `test_no_guide_still_gives_the_wildcard_as_the_default`
#[test]
fn no_guide_still_gives_the_wildcard_as_the_default() {
    let mut offenders = Vec::new();
    for name in guides() {
        let text = read(&name);
        for pattern in STALE_DEFAULT {
            if Regex::new(pattern).expect("a pattern").is_match(&text) {
                offenders.push(format!("{name}: {pattern}"));
            }
        }
    }
    assert!(offenders.is_empty(), "{offenders:?}");
}

/// `test_the_iphone_setup_starts_with_making_the_web_ui_reachable`
#[test]
fn the_iphone_setup_starts_with_making_the_web_ui_reachable() {
    for (name, heading) in [
        (
            "docs/configuration.md",
            "## Recommended iPhone setup: Shortcuts + Bark",
        ),
        (
            "docs/configuration.zh-CN.md",
            "## iPhone 推荐用法：快捷指令 + Bark",
        ),
    ] {
        let section = section(name, heading);
        let first_steps = &section[..section.find("\n1. ").expect("a first step")];

        assert!(
            first_steps.contains("network_security.bind_interface"),
            "{name}"
        );
        assert!(first_steps.contains(&format!("\"{WILDCARD}\"")), "{name}");
        assert!(first_steps.contains(LOOPBACK), "{name}");
    }
}

/// `test_the_guides_say_which_installs_keep_their_old_address`: a `config.toml` of an earlier
/// version has `0.0.0.0` written in it, and it stays so until the user changes it.
#[test]
fn the_guides_say_which_installs_keep_their_old_address() {
    for (name, words) in [
        (
            "docs/configuration.md",
            format!("`bind_interface = \"{WILDCARD}\"` written in it"),
        ),
        (
            "docs/configuration.zh-CN.md",
            format!("`bind_interface = \"{WILDCARD}\"`，不改这一行"),
        ),
    ] {
        assert!(read(name).contains(&words), "{name}");
    }
}

/// `test_the_workflow_guide_says_the_lan_addresses_need_the_key`
#[test]
fn the_workflow_guide_says_the_lan_addresses_need_the_key() {
    for (name, line_start) in [
        ("docs/workflow.md", "- Open (local):"),
        ("docs/workflow.zh-CN.md", "- 打开（本机）："),
    ] {
        let line = row(name, line_start);

        assert!(line.contains("network_security.bind_interface"), "{name}");
        assert!(line.contains(&format!("\"{WILDCARD}\"")), "{name}");
        let key = line
            .find("network_security.bind_interface")
            .expect("the key");
        let host = line.find("ai.local").expect("the mDNS name");
        assert!(key < host, "{name}: the key comes after ai.local");
    }
}

/// `test_the_readmes_name_the_default_next_to_the_env_var`
#[test]
fn the_readmes_name_the_default_next_to_the_env_var() {
    for (name, words) in [
        ("README.md", "default 127.0.0.1 (this computer only)"),
        ("README.zh-CN.md", "默认 127.0.0.1（只有本机）"),
    ] {
        let line = row(name, &format!("export {ENV_HOST}="));
        assert!(line.contains(words), "{name}");
    }
}

/// `test_the_template_comment_names_the_default`
#[test]
fn the_template_comment_names_the_default() {
    let lines: Vec<&str> = TEMPLATE.split('\n').collect();
    let index = lines
        .iter()
        .position(|line| line.starts_with("bind_interface = "))
        .expect("the template has bind_interface");
    let mut block: Vec<&str> = Vec::new();
    for line in lines[..index].iter().rev() {
        if !line.starts_with('#') {
            break;
        }
        block.push(line);
    }
    block.reverse();
    let comment = block.join("\n");

    assert!(
        comment.contains("127.0.0.1=this computer only, the default"),
        "{comment}"
    );
    assert_eq!(lines[index], format!("bind_interface = \"{LOOPBACK}\""));
}

/// `test_the_manual_test_help_names_the_default`: the help of `web --host` names loopback, and
/// the wildcard is not offered as the default.
#[test]
fn the_web_help_names_the_default() {
    let output = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"))
        .args(["web", "--help"])
        .output()
        .expect("run the program");
    let help = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "{help}");
    let host = help
        .split("--host")
        .nth(1)
        .and_then(|rest| rest.split("--port").next())
        .expect("the help of --host");
    assert!(host.contains(LOOPBACK), "{host}");
    assert!(!help.contains(WILDCARD), "{help}");
}
