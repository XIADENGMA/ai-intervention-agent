//! `build_info_at` reports a checkout only for this project's own source tree.
//!
//! The cases follow `test_build_info_belongs_to_this_checkout_r1081.py`, with the Rust layout
//! `<root>/crates/<crate>` in place of `<root>/src/<package>`. They use real `git` in temporary
//! trees, and skip when git is not installed.

use std::path::{Path, PathBuf};
use std::process::Command;

use ai_intervention_agent::process_meta::{BuildInfo, build_info_at, is_this_project};

fn git_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

fn git(tree: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(tree)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn unknown() -> BuildInfo {
    BuildInfo {
        git_commit: "unknown".into(),
        git_branch: "unknown".into(),
        git_dirty: "unknown".into(),
    }
}

fn repository(root: &Path, branch: &str) {
    std::fs::create_dir_all(root).expect("create root");
    git(root, &["init", "-q", "-b", branch]);
}

fn commit_all(root: &Path) {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "commit"]);
}

/// A workspace root with one crate under `crates/<dir>` whose manifest names `package`.
fn checkout(root: &Path, dir: &str, package: &str) -> PathBuf {
    let crate_dir = root.join("crates").join(dir);
    std::fs::create_dir_all(&crate_dir).expect("create crate dir");
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n",
    )
    .expect("write workspace manifest");
    std::fs::write(
        crate_dir.join("Cargo.toml"),
        format!("[package]\nname = \"{package}\"\nversion = \"0.0.0\"\n"),
    )
    .expect("write crate manifest");
    crate_dir
}

#[test]
fn a_checkout_reports_commit_branch_and_a_clean_tree() {
    if !git_available() {
        return;
    }
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("checkout");
    repository(&root, "release");
    let crate_dir = checkout(&root, "ai-intervention-agent", "ai-intervention-agent");
    commit_all(&root);
    assert_eq!(
        build_info_at(&crate_dir),
        BuildInfo {
            git_commit: git(&root, &["rev-parse", "--short", "HEAD"]),
            git_branch: "release".into(),
            git_dirty: "no".into(),
        }
    );
}

#[test]
fn an_uncommitted_file_makes_the_tree_dirty() {
    if !git_available() {
        return;
    }
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("checkout");
    repository(&root, "release");
    let crate_dir = checkout(&root, "ai-intervention-agent", "ai-intervention-agent");
    commit_all(&root);
    std::fs::write(root.join("scratch.txt"), "x\n").expect("write scratch");
    assert_eq!(build_info_at(&crate_dir).git_dirty, "yes");
}

#[test]
fn a_linked_worktree_is_a_checkout_too() {
    if !git_available() {
        return;
    }
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("checkout");
    repository(&root, "release");
    checkout(&root, "ai-intervention-agent", "ai-intervention-agent");
    commit_all(&root);
    let worktree = tmp.path().join("worktree");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            worktree.to_str().expect("utf-8 path"),
        ],
    );
    assert!(worktree.join(".git").is_file());
    let info = build_info_at(&worktree.join("crates/ai-intervention-agent"));
    assert_eq!(info.git_branch, "feature");
    assert_eq!(
        info.git_commit,
        git(&worktree, &["rev-parse", "--short", "HEAD"])
    );
}

#[test]
fn the_project_name_is_compared_the_way_pip_does() {
    if !git_available() {
        return;
    }
    for name in ["AI_Intervention.Agent", "ai_intervention_agent"] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("checkout");
        repository(&root, "release");
        let crate_dir = checkout(&root, "anything", name);
        commit_all(&root);
        assert_eq!(build_info_at(&crate_dir).git_branch, "release", "{name}");
        assert!(is_this_project(name));
    }
}

#[test]
fn an_installed_copy_inside_a_repository_reports_unknown() {
    if !git_available() {
        return;
    }
    for place in [
        ".cargo/registry/src/index/ai-intervention-agent-1.9.2",
        "vendor/ai-intervention-agent",
        "app/ai-intervention-agent",
        "vendor/crates-not/ai-intervention-agent",
    ] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let project = tmp.path().join("project");
        repository(&project, "secret-feature");
        std::fs::write(project.join("app.rs"), "fn main() {}\n").expect("write app");
        commit_all(&project);
        std::fs::write(project.join("notes.txt"), "not committed\n").expect("write notes");
        let copy = project.join(place);
        std::fs::create_dir_all(&copy).expect("create copy");
        std::fs::write(
            copy.join("Cargo.toml"),
            "[package]\nname = \"ai-intervention-agent\"\nversion = \"0.0.0\"\n",
        )
        .expect("write manifest");
        assert_eq!(build_info_at(&copy), unknown(), "{place}");
    }
}

#[test]
fn a_vendored_copy_in_another_project_is_not_this_checkout() {
    if !git_available() {
        return;
    }
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("someone-elses-app");
    repository(&root, "main");
    let crate_dir = checkout(&root, "someone-elses-app", "someone-elses-app");
    commit_all(&root);
    assert_eq!(build_info_at(&crate_dir), unknown());
}

#[test]
fn a_source_tree_without_git_is_unknown() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let crate_dir = checkout(
        &tmp.path().join("archive"),
        "ai-intervention-agent",
        "ai-intervention-agent",
    );
    assert_eq!(build_info_at(&crate_dir), unknown());
}

#[test]
fn an_unreadable_or_nameless_manifest_is_unknown() {
    if !git_available() {
        return;
    }
    for text in [
        "[package\nname = ",
        "",
        "[dependencies]\nx = 1\n",
        "[package]\nversion = \"0\"\n",
    ] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("checkout");
        repository(&root, "main");
        let crate_dir = checkout(&root, "ai-intervention-agent", "ai-intervention-agent");
        std::fs::write(crate_dir.join("Cargo.toml"), text).expect("write manifest");
        commit_all(&root);
        assert_eq!(build_info_at(&crate_dir), unknown(), "{text:?}");
    }
}

#[test]
fn a_checkout_without_a_workspace_manifest_is_unknown() {
    if !git_available() {
        return;
    }
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("checkout");
    repository(&root, "main");
    let crate_dir = checkout(&root, "ai-intervention-agent", "ai-intervention-agent");
    std::fs::remove_file(root.join("Cargo.toml")).expect("remove workspace manifest");
    commit_all(&root);
    assert_eq!(build_info_at(&crate_dir), unknown());
}

#[test]
fn a_copy_elsewhere_in_the_checkout_is_not_its_source() {
    if !git_available() {
        return;
    }
    for place in ["build/ai-intervention-agent", "docs/pkg"] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("checkout");
        repository(&root, "main");
        checkout(&root, "ai-intervention-agent", "ai-intervention-agent");
        let copy = root.join(place);
        std::fs::create_dir_all(&copy).expect("create copy");
        std::fs::write(
            copy.join("Cargo.toml"),
            "[package]\nname = \"ai-intervention-agent\"\nversion = \"0.0.0\"\n",
        )
        .expect("write manifest");
        commit_all(&root);
        assert_eq!(build_info_at(&copy), unknown(), "{place}");
    }
}

#[test]
fn this_checkout_reports_a_commit() {
    // The directory the tests were built from is this checkout, unless it is an archive.
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    if !here.join("../../.git").exists() || !git_available() {
        return;
    }
    let info = build_info_at(here);
    assert!(
        (7..=40).contains(&info.git_commit.len())
            && info.git_commit.chars().all(|c| c.is_ascii_hexdigit()),
        "{info:?}"
    );
    assert_ne!(info.git_branch, "unknown");
    assert!(matches!(info.git_dirty.as_str(), "yes" | "no"));
}
