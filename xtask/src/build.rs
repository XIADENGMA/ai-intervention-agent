//! `cargo xtask build`: the release binary, with the page inside it.
//!
//! The binary embeds `assets/wasm/` while it compiles, so the order cannot change. First the page
//! (`build-ui`). Then the size gate, on the files that were just made. Then the server in the
//! release profile. A server that is built before the page answers `GET /` with a 503.
//!
//! `--locked` makes the build fail when `Cargo.lock` is out of date, so a release build never
//! changes the lock file by itself.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};

use crate::ui;

/// The package, and the name of its binary.
const PACKAGE: &str = "ai-intervention-agent";

/// Build the page, check its size and build the release binary.
///
/// With `skip_ui` the files that `assets/wasm/` already holds go into the binary as they are.
/// The size gate still runs, because it measures what is about to be embedded.
pub fn run(root: &Path, skip_ui: bool) -> Result<()> {
    if skip_ui {
        if ui::page_build_note(root).is_some() {
            bail!(
                "--skip-ui needs the files of an earlier build in {}. Run `cargo xtask build-ui` \
                 first, or leave out --skip-ui",
                ui::OUT_DIR
            );
        }
    } else {
        ui::build_ui(root, None)?;
    }

    ui::step("size gate");
    ui::size_gate(root, None, ui::BUDGET_KB)?;

    ui::step("cargo build --release");
    let binary = cargo_build(root)?;
    let bytes = fs::metadata(&binary)
        .with_context(|| format!("stat {}", binary.display()))?
        .len();
    println!("{}  {bytes} bytes", binary.display());
    Ok(())
}

/// Build the server in the release profile and return the path of the executable that cargo
/// reports.
fn cargo_build(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(&cargo)
        .current_dir(root)
        .args(["build", "--release", "--locked", "--package", PACKAGE])
        .arg("--message-format=json-render-diagnostics")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| ui::not_found(&cargo, &error))?;
    if !output.status.success() {
        bail!("cargo build failed ({})", output.status);
    }
    executable_path(&String::from_utf8_lossy(&output.stdout), PACKAGE)
        .ok_or_else(|| anyhow!("cargo did not report an executable for {PACKAGE}"))
}

/// The executable of the binary target `name` in the JSON lines of
/// `cargo build --message-format=json`.
pub fn executable_path(json_lines: &str, name: &str) -> Option<PathBuf> {
    json_lines
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .filter(|message| message["target"]["name"] == name)
        .filter(|message| {
            message["target"]["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"))
        })
        .filter_map(|message| message["executable"].as_str().map(PathBuf::from))
        .next_back()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_executable_comes_from_the_binary_target_of_the_package() {
        let lines = [
            r#"{"reason":"compiler-artifact","target":{"name":"ai_intervention_agent","kind":["lib"]},"filenames":["/t/libai_intervention_agent.rlib"],"executable":null}"#,
            r#"{"reason":"compiler-artifact","target":{"name":"ai-intervention-agent","kind":["bin"]},"filenames":["/t/ai-intervention-agent"],"executable":"/t/ai-intervention-agent"}"#,
            r#"{"reason":"build-finished","success":true}"#,
            "not json",
        ]
        .join("\n");
        assert_eq!(
            executable_path(&lines, PACKAGE),
            Some(PathBuf::from("/t/ai-intervention-agent"))
        );
        assert_eq!(executable_path(&lines, "other"), None);
    }

    #[test]
    fn a_library_with_the_same_name_is_not_the_executable() {
        let lines = r#"{"reason":"compiler-artifact","target":{"name":"ai-intervention-agent","kind":["lib"]},"executable":"/t/x"}"#;
        assert_eq!(executable_path(lines, PACKAGE), None);
    }

    #[test]
    fn a_build_that_made_no_executable_reports_none() {
        let lines = r#"{"reason":"compiler-artifact","target":{"name":"ai-intervention-agent","kind":["bin"]},"executable":null}"#;
        assert_eq!(executable_path(lines, PACKAGE), None);
    }

    #[test]
    fn the_package_is_the_one_the_workspace_builds() {
        let manifest = include_str!("../../crates/ai-intervention-agent/Cargo.toml");
        assert!(manifest.contains(&format!("name = \"{PACKAGE}\"")));
    }
}
