//! Replays `contract/vectors/misc_skill_scan.json`, recorded from the directory rules of
//! `skill_catalog.py`. Each scenario is a file tree and a list of calls. The test builds the tree
//! in a temp directory and calls the Rust copies. The read of the clock is counted, because the
//! Python walk reads it in a fixed order and a stop in the middle shows in the count.
//!
//! The tree steps are listed in the module docs of `tools/golden/vectors/misc_skill_scan.py`.
#![cfg(unix)]

use std::cell::Cell;
use std::fs::{self, File, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Command;

use ai_intervention_agent::skills::{Kind, SkillCache, SkillRoot, resolve_skill_roots, scan_roots};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// The tree of one scenario. The folder is called `tree`, as in the recorder, so that a label
/// made from the last two parts of a path is the same.
struct Fixture {
    _base: tempfile::TempDir,
    tree: PathBuf,
    chmods: Vec<PathBuf>,
}

impl Fixture {
    fn new() -> Self {
        let base = tempfile::tempdir().expect("temp dir");
        let tree = base.path().join("tree");
        fs::create_dir(&tree).expect("tree dir");
        Self {
            _base: base,
            tree,
            chmods: Vec::new(),
        }
    }

    fn text(&self) -> String {
        self.tree.to_string_lossy().into_owned()
    }

    fn fill(&self, text: &str) -> String {
        text.replace("{tree}", &self.text())
    }

    fn fill_value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.fill(text)),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.fill_value(item)).collect())
            }
            other => other.clone(),
        }
    }

    fn path_of(&self, value: &Value) -> Option<PathBuf> {
        value.as_str().map(|text| PathBuf::from(self.fill(text)))
    }

    fn apply(&mut self, steps: &Value) {
        for step in steps.as_array().expect("tree steps") {
            let kind = step[0].as_str().expect("step kind");
            let target = self.tree.join(step[1].as_str().expect("step path"));
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("mkdir");
            }
            match kind {
                "dir" => fs::create_dir_all(&target).expect("mkdir"),
                "file" => fs::write(&target, text_of(&step[2])).expect("write"),
                "bytes" => {
                    fs::write(&target, from_hex(step[2].as_str().expect("hex"))).expect("write")
                }
                "link" => {
                    symlink(self.fill(step[2].as_str().expect("target")), &target).expect("link")
                }
                "fifo" => {
                    let status = Command::new("mkfifo")
                        .arg(&target)
                        .status()
                        .expect("mkfifo");
                    assert!(status.success(), "mkfifo failed");
                }
                "chmod" => {
                    let mode = u32::try_from(step[2].as_u64().expect("mode")).expect("mode");
                    fs::set_permissions(&target, Permissions::from_mode(mode)).expect("chmod");
                    self.chmods.push(target);
                }
                "remove" => {
                    let meta = fs::symlink_metadata(&target).expect("stat");
                    if meta.is_dir() {
                        fs::remove_dir_all(&target).expect("rmdir");
                    } else {
                        fs::remove_file(&target).expect("rm");
                    }
                }
                other => panic!("unknown step {other}"),
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // A folder without rights cannot be removed with its content.
        self.chmods.sort_by_key(|path| path.components().count());
        for path in &self.chmods {
            let _ = fs::set_permissions(path, Permissions::from_mode(0o755));
        }
    }
}

fn text_of(spec: &Value) -> String {
    match spec {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            let count = usize::try_from(parts[2].as_u64().expect("count")).expect("count");
            format!(
                "{}{}{}",
                parts[0].as_str().expect("head"),
                parts[1].as_str().expect("fill").repeat(count),
                parts[3].as_str().expect("tail")
            )
        }
        other => panic!("bad file text {other}"),
    }
}

fn from_hex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex byte"))
        .collect()
}

fn kind_of(value: &Value) -> Kind {
    match value.as_str().expect("kind") {
        "skill" => Kind::Skill,
        "command" => Kind::Command,
        other => panic!("unknown kind {other}"),
    }
}

/// A clock that counts its reads: the first gives `start`, then `start + step`, and so on.
struct StepClock {
    start: f64,
    step: f64,
    reads: Cell<u32>,
}

impl StepClock {
    fn new(spec: &Value) -> Self {
        Self {
            start: spec["start"].as_f64().expect("start"),
            step: spec["step"].as_f64().expect("step"),
            reads: Cell::new(0),
        }
    }

    fn read(&self) -> f64 {
        let reads = self.reads.get();
        self.reads.set(reads + 1);
        self.start + self.step * f64::from(reads)
    }
}

/// Whether this process can read a file that has no mode bits. A user with special rights can,
/// and the scenarios that rely on a refusal do not apply to it.
fn runs_with_special_rights() -> bool {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("closed");
    fs::write(&file, "x").expect("write");
    fs::set_permissions(&file, Permissions::from_mode(0o000)).expect("chmod");
    File::open(&file).is_ok()
}

fn shown(catalog: &ai_intervention_agent::skills::Catalog, clock: &StepClock) -> Value {
    let mut value = catalog.to_json();
    value["reads"] = json!(clock.reads.get());
    value
}

fn run_call(fixture: &mut Fixture, cache: &SkillCache, call: &Value) -> Option<Value> {
    match call["op"].as_str().expect("op") {
        "mutate" => {
            fixture.apply(&call["tree"]);
            None
        }
        "invalidate" => {
            cache.invalidate();
            None
        }
        "resolve" => {
            let configured = fixture.fill_value(&call["configured"]);
            let home = fixture.path_of(&call["home"]);
            let cwd = fixture.path_of(&call["cwd"]);
            let roots = resolve_skill_roots(&configured, home.as_deref(), cwd.as_deref());
            let tree = fixture.text();
            Some(json!(
                roots
                    .iter()
                    .map(|root| json!([
                        root.path.to_string_lossy().replace(&tree, "{tree}"),
                        root.kind.as_str(),
                        root.label
                    ]))
                    .collect::<Vec<_>>()
            ))
        }
        "scan" => {
            let roots: Vec<SkillRoot> = call["roots"]
                .as_array()
                .expect("roots")
                .iter()
                .map(|root| SkillRoot {
                    path: PathBuf::from(fixture.fill(root[0].as_str().expect("path"))),
                    kind: kind_of(&root[1]),
                    label: root[2].as_str().expect("label").to_owned(),
                })
                .collect();
            let clock = StepClock::new(&call["clock"]);
            let limit = usize::try_from(call["limit"].as_u64().expect("limit")).expect("limit");
            let budget = call["budget"].as_f64().expect("budget");
            let catalog = scan_roots(&roots, limit, budget, &|| clock.read());
            Some(shown(&catalog, &clock))
        }
        "catalog" => {
            let configured = fixture.fill_value(&call["configured"]);
            let home = fixture.path_of(&call["home"]);
            let cwd = fixture.path_of(&call["cwd"]);
            let clock = StepClock::new(&call["clock"]);
            let ttl = call["ttl"].as_f64().expect("ttl");
            let catalog =
                cache.get_catalog(&configured, home.as_deref(), cwd.as_deref(), ttl, &|| {
                    clock.read()
                });
            Some(shown(&catalog, &clock))
        }
        other => panic!("unknown call {other}"),
    }
}

/// Plays the scenarios of a vector file and expects at least `least` of them to run.
fn replay_scenarios(vector: &str, least: usize) {
    let data = vectors::load(vector).expect("load vectors");
    let special = runs_with_special_rights();
    let mut replay = Replay::new();
    let mut played = 0;
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        let name = scenario["name"].as_str().expect("name");
        if scenario["needs_permissions"].as_bool() == Some(true) && special {
            continue;
        }
        played += 1;
        let mut fixture = Fixture::new();
        fixture.apply(&scenario["tree"]);
        let cache = SkillCache::new();
        for (index, call) in scenario["calls"]
            .as_array()
            .expect("calls")
            .iter()
            .enumerate()
        {
            if let Some(got) = run_call(&mut fixture, &cache, call) {
                replay.check(
                    &format!("{name} {}", call["op"]),
                    &json!([name, index, call]),
                    &got,
                    &call["out"],
                );
            }
        }
    }
    assert!(played >= least, "only {played} scenarios ran");
    replay.finish(vector);
}

#[test]
fn every_scenario_gives_the_recorded_answers() {
    replay_scenarios("misc_skill_scan", 8);
}

/// The trees and calls of `tests/test_skill_catalog_r721.py`, recorded in the same format by
/// `tools/golden/vectors/routes_skill_catalog.py`.
#[test]
fn the_trees_of_the_python_skill_tests_give_the_recorded_answers() {
    replay_scenarios("routes_skill_catalog", 21);
}

#[test]
fn a_directory_gives_at_most_four_thousand_names() {
    // Which names come first depends on the file system, so only the number is checked.
    let dir = tempfile::tempdir().expect("temp dir");
    for index in 0..4100 {
        fs::write(dir.path().join(format!("f{index}.md")), "# c\n").expect("write");
    }
    let root = SkillRoot {
        path: dir.path().to_path_buf(),
        kind: Kind::Command,
        label: "many".to_owned(),
    };
    let catalog = scan_roots(&[root], 10_000, 1000.0, &|| 0.0);
    assert_eq!(catalog.skills.len(), 4000);
    assert!(!catalog.truncated);
}
