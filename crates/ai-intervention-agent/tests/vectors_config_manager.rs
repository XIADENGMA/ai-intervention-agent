//! Replays `contract/vectors/config_manager.json.gz`, recorded by
//! `tools/golden/vectors/config_manager.py` from the Python `ConfigManager` on real temp files.
//!
//! Each scenario is a start (files on disk, the path the manager gets) and a list of steps. After
//! every step the replay builds the same summary as the recorder: what the step returned, the
//! file the manager uses, hashes of the file text and of the config in memory, whether the file
//! was written, the flags of the manager, the callbacks that ran and the files in the directory.
//! Time is a manual clock, the save timer waits for a step to fire it, and the watcher is
//! started but not run, as in the recorder. A scenario stops at its first step that differs,
//! because the later steps build on it.
//!
//! Two default texts of `[feedback]` are not the ones of the oracle, on purpose (see
//! [`OracleView`]). The vector holds hashes of what the oracle wrote, and a hash cannot follow an
//! edit of the text, so the replay reads those two texts as the oracle's before it hashes or
//! compares anything.
//!
//! To see what Rust has at one step, set `AIIA_EXPLAIN=SCENARIO:STEP`. `AIIA_SHOW_DIFFS=1` shows
//! it at the first step that differs in every scenario, and `AIIA_ONLY=PART` replays the
//! scenarios whose id contains `PART`. The recorder takes `--explain SCENARIO STEP` for the
//! Python side.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::future::Future;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::error::ConfigError;
use ai_intervention_agent::config::files::decode_utf8_sig;
use ai_intervention_agent::config::paths::{DEFAULT_CONFIG_TEMPLATE, PathContext, Platform};
use ai_intervention_agent::config::pyjson::dumps_indent2;
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::toml_engine::parse_toml;
use ai_intervention_agent::config::watcher::Pace;
use ai_intervention_agent::config::{ConfigCallback, ConfigManager};
use aiia_contract::vectors::{self, Replay};
use base64::Engine;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

const ENV_NAME: &str = "AI_INTERVENTION_AGENT_CONFIG_FILE";

type Calls = Arc<Mutex<Vec<String>>>;

/// A watcher that never looks again. The recorder starts the watcher with a thread that does
/// not run, and so does this.
struct NeverPace;

impl Pace for NeverPace {
    fn wait(&mut self, _interval: Duration) -> impl Future<Output = ()> + Send {
        std::future::pending()
    }
}

/// The keys of `[feedback]` whose default text is not the default text of the oracle, on purpose.
const DIVERGED_KEYS: [&str; 2] = ["resubmit_prompt", "prompt_suffix"];

static VIEW: OnceLock<OracleView> = OnceLock::new();

fn view() -> &'static OracleView {
    VIEW.get().expect("the view is made before the replay")
}

/// What this program says in the places where its default texts show, said as the oracle said it.
///
/// The server has other defaults for `resubmit_prompt` and `prompt_suffix` than the oracle (the
/// template and the model of `[feedback]`). A file that the manager writes from the template, and
/// the configuration that it holds, carry those texts, so their hashes differ from the recorded
/// ones. The replay maps the texts of this program back to the texts of the oracle at the three
/// places where they show, and then it hashes: the comments above a key and the key line in a
/// copy of the template, and the value in a dump. Nothing else is mapped, so any other difference
/// still shows. The oracle's template is the one that the vector holds in its corpus.
struct OracleView {
    /// Pairs of (text of this program, text of the oracle) for lines of the template.
    lines: Vec<(String, String)>,
    /// Pairs of (value of this program, value of the oracle), as the quoted text that a dump or a
    /// TOML line holds.
    values: Vec<(String, String)>,
}

impl OracleView {
    fn new(oracle_template: &str, template: &str) -> Self {
        let mut lines = Vec::new();
        let mut values = Vec::new();
        for key in DIVERGED_KEYS {
            let (new_comments, new_line) = key_lines(template, key);
            let (old_comments, old_line) = key_lines(oracle_template, key);
            lines.push((new_comments, old_comments));
            lines.push((new_line, old_line));
            let new_value = feedback_text(template, key);
            let old_value = feedback_text(oracle_template, key);
            values.push((quoted(&new_value), quoted(&old_value)));
        }
        Self { lines, values }
    }

    fn text(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (ours, oracle) in self.lines.iter().chain(&self.values) {
            out = out.replace(ours, oracle);
        }
        out
    }

    fn bytes(&self, bytes: &[u8]) -> Vec<u8> {
        match std::str::from_utf8(bytes) {
            Ok(text) => self.text(text).into_bytes(),
            Err(_) => bytes.to_vec(),
        }
    }

    /// A value of a step, with each text that is a default of this program read as the oracle's.
    fn value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => {
                let quoted_text = quoted(text);
                let found = self.values.iter().find(|(ours, _)| *ours == quoted_text);
                match found {
                    Some((_, oracle)) => serde_json::from_str(oracle).expect("a quoted text"),
                    None => value.clone(),
                }
            }
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.value(item)).collect())
            }
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, item)| (key.clone(), self.value(item)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("a text is JSON")
}

/// The comment lines above `key` in `[feedback]` of a template, and the line of the key.
fn key_lines(template: &str, key: &str) -> (String, String) {
    let lines: Vec<&str> = template.split_inclusive('\n').collect();
    let header = lines
        .iter()
        .position(|line| line.trim_end() == "[feedback]")
        .expect("the template has [feedback]");
    let prefix = format!("{key} = ");
    let at = header
        + lines[header..]
            .iter()
            .position(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("the template has {key}"));
    let mut start = at;
    while start > 0 && lines[start - 1].starts_with('#') {
        start -= 1;
    }
    (lines[start..at].concat(), lines[at].to_owned())
}

fn feedback_text(template: &str, key: &str) -> String {
    let parsed = parse_toml(template).expect("the template is TOML");
    parsed["feedback"][key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is a text"))
        .to_owned()
}

fn digest(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The value with the keys of every object sorted, as `sort_keys=True` of Python does.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|key| (key.clone(), sorted(&map[key])))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

/// What the config file says, as the `meaning` of the recorder builds it: parsed, the keys
/// sorted, and hashed. A file that does not parse gives null.
fn meaning(path: &Path) -> Value {
    let Ok(bytes) = fs::read(path) else {
        return Value::Null;
    };
    let Ok(text) = decode_utf8_sig(bytes) else {
        return Value::Null;
    };
    let parsed = if path.extension().is_some_and(|ext| ext == "toml") {
        parse_toml(&text).map(Value::Object).ok()
    } else {
        serde_json::from_str::<Value>(&text).ok()
    };
    parsed.map_or(Value::Null, |value| {
        let dump = dumps_indent2(&sorted(&value));
        Value::String(digest(view().text(&dump).as_bytes()))
    })
}

fn error_kind(error: &ConfigError) -> &'static str {
    match error {
        ConfigError::Validation(_) => "validation",
        ConfigError::Content(_) => "content",
        ConfigError::Other(_) => "type",
        ConfigError::FileNotFound(_)
        | ConfigError::Read { .. }
        | ConfigError::Write { .. }
        | ConfigError::UnreadableOnDisk(_) => "io",
    }
}

fn unit(result: Result<(), ConfigError>) -> Value {
    match result {
        Ok(()) => Value::Null,
        Err(error) => json!({"error": error_kind(&error)}),
    }
}

fn io_failure(error: &std::io::Error) -> Value {
    let kind = if error.kind() == std::io::ErrorKind::InvalidData {
        "content"
    } else {
        "io"
    };
    json!({"error": kind})
}

/// A float as the recorder writes it: the Python text for the ones that JSON cannot hold.
fn float_value(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else if value.is_nan() {
        json!("nan")
    } else if value > 0.0 {
        json!("inf")
    } else {
        json!("-inf")
    }
}

fn flag(step: &Value, name: &str, default: bool) -> bool {
    step.get(name).and_then(Value::as_bool).unwrap_or(default)
}

fn text<'a>(step: &'a Value, name: &str) -> &'a str {
    step[name]
        .as_str()
        .unwrap_or_else(|| panic!("step field {name} is not text: {step}"))
}

fn table<'a>(step: &'a Value, name: &str) -> &'a Map<String, Value> {
    step[name]
        .as_object()
        .unwrap_or_else(|| panic!("step field {name} is not an object: {step}"))
}

fn spec_bytes(corpus: &Map<String, Value>, spec: &Value) -> Vec<u8> {
    let spec = match spec.get("corpus").and_then(Value::as_str) {
        Some(name) => &corpus[name],
        None => spec,
    };
    if let Some(encoded) = spec.get("b64").and_then(Value::as_str) {
        return base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("base64 in the vectors");
    }
    text(spec, "text").as_bytes().to_vec()
}

/// Set the modification time by hand. Two writes in a row often get the same time from the
/// file system, and the manager decides by that time.
fn stamp(stamp: &mut u64, path: &Path) -> std::io::Result<()> {
    *stamp += 10;
    fs::OpenOptions::new()
        .write(true)
        .open(path)?
        .set_modified(UNIX_EPOCH + Duration::from_secs(*stamp))
}

fn put(
    root: &Path,
    corpus: &Map<String, Value>,
    clock_stamp: &mut u64,
    relative: &str,
    spec: &Value,
) {
    let path = root.join(relative);
    if spec.get("dir").and_then(Value::as_bool) == Some(true) {
        fs::create_dir_all(&path).expect("make directory");
        return;
    }
    fs::create_dir_all(path.parent().expect("parent")).expect("make parent");
    fs::write(&path, spec_bytes(corpus, spec)).expect("write file");
    let mode = spec.get("mode").and_then(Value::as_u64).unwrap_or(0o644);
    fs::set_permissions(&path, fs::Permissions::from_mode(mode as u32)).expect("set mode");
    stamp(clock_stamp, &path).expect("set time");
}

fn listing(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .expect("below the root")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                out.push(format!("{relative}/"));
                walk(&path, root, out);
            } else {
                out.push(relative);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn make_callbacks(calls: &Calls) -> BTreeMap<&'static str, ConfigCallback> {
    let mut callbacks = BTreeMap::new();
    for name in ["a", "b", "bad"] {
        let calls = Arc::clone(calls);
        let callback: ConfigCallback = Arc::new(move || {
            calls.lock().unwrap().push(name.to_owned());
            if name == "bad" {
                // Unwinding without the panic hook keeps the test output free of a message
                // that is expected here.
                std::panic::resume_unwind(Box::new(name));
            }
        });
        callbacks.insert(name, callback);
    }
    callbacks
}

/// One scenario: a manager and the directory it works in.
///
/// `root` is the last field on purpose. Fields drop in the order they are declared, and a manager
/// that drops writes a change that still waits for its write (`Shared::drop`). With the directory
/// first, that write made the directory again after it was removed, and each of the 153
/// scenarios left one in the temp folder on every run. `finish` checks that nothing is left.
struct Driver<'a> {
    corpus: &'a Map<String, Value>,
    clock: Arc<ManualClock>,
    timers: Arc<ManualTimers>,
    manager: ConfigManager,
    calls: Calls,
    callbacks: BTreeMap<&'static str, ConfigCallback>,
    stamp: u64,
    root: tempfile::TempDir,
}

impl<'a> Driver<'a> {
    fn open(corpus: &'a Map<String, Value>, setup: &Value) -> (Self, Value) {
        let root = tempfile::Builder::new()
            .prefix("aiia-manager-")
            .tempdir()
            .expect("temp dir");
        let mut stamp = 1_000_000_000;
        if let Some(files) = setup.get("files").and_then(Value::as_object) {
            for (relative, spec) in files {
                put(root.path(), corpus, &mut stamp, relative, spec);
            }
        }
        let clock = Arc::new(ManualClock::new(1_800_000_000.0 - 1000.0));
        clock.advance(1000.0);
        let timers = Arc::new(ManualTimers::new());
        let root_text = root.path().to_string_lossy().into_owned();
        let (argument, env) = match setup.get("env").and_then(Value::as_str) {
            None => {
                let config = setup.get("config").and_then(Value::as_str);
                (
                    root.path()
                        .join(config.unwrap_or("config.toml"))
                        .to_string_lossy()
                        .into_owned(),
                    MapEnv::default(),
                )
            }
            Some(relative) => {
                let value = if relative.is_empty() {
                    root_text.clone()
                } else {
                    format!("{root_text}/{relative}")
                };
                ("config.toml".to_owned(), MapEnv::new([(ENV_NAME, &value)]))
            }
        };
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let manager = ConfigManager::open_in(&argument, &ctx, clock.clone(), timers.clone());
        let calls: Calls = Arc::default();
        let callbacks = make_callbacks(&calls);
        let driver = Self {
            corpus,
            clock,
            timers,
            manager,
            calls,
            callbacks,
            stamp,
            root,
        };
        let record = driver.record(false, Value::Null);
        (driver, record)
    }

    /// End the scenario: the manager drops first and may write, then the directory goes. Nothing
    /// of the directory may be left in the temp folder.
    fn finish(self, id: &str) {
        let root = self.root.path().to_path_buf();
        drop(self);
        assert!(
            !root.exists(),
            "{id}: the scenario left {} behind",
            root.display()
        );
    }

    fn relative(&self, path: &Path) -> String {
        match path.strip_prefix(self.root.path()) {
            Ok(inside) => inside.to_string_lossy().replace('\\', "/"),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }

    fn file_stamp(&self) -> Option<(u64, i64)> {
        let info = fs::metadata(self.manager.config_file()).ok()?;
        Some((info.ino(), info.mtime() * 1_000_000_000 + info.mtime_nsec()))
    }

    fn run(&mut self, step: &Value) -> Value {
        let before = self.file_stamp();
        self.calls.lock().unwrap().clear();
        let ret = self.apply(step);
        let wrote = before != self.file_stamp();
        self.record(wrote, ret)
    }

    fn record(&self, wrote: bool, ret: Value) -> Value {
        let config_file = self.manager.config_file();
        let (file, mode) = match fs::read(&config_file) {
            Ok(bytes) => {
                let mode = fs::metadata(&config_file)
                    .map(|info| format!("{:o}", info.permissions().mode() & 0o7777))
                    .ok();
                (Some(digest(&view().bytes(&bytes))), mode)
            }
            Err(_) => (None, None),
        };
        let everything = Value::Object(self.manager.get_all());
        let all = view().text(&dumps_indent2(&everything));
        let all_sorted = view().text(&dumps_indent2(&sorted(&everything)));
        let calls = std::mem::take(&mut *self.calls.lock().unwrap());
        json!({
            "ret": view().value(&ret),
            "cfg": self.relative(&config_file),
            "file": file,
            "data": meaning(&config_file),
            "mode": mode,
            "wrote": wrote,
            "all": digest(all.as_bytes()),
            "all_sorted": digest(all_sorted.as_bytes()),
            "invalid": self.manager.on_disk_config_invalid(),
            "epoch": self.manager.cache_epoch(),
            "timers": self.timers.pending_delays().len(),
            "watching": self.manager.is_file_watcher_running(),
            "calls": calls,
            "dir": listing(self.root.path()),
        })
    }

    fn callback(&self, step: &Value) -> &ConfigCallback {
        &self.callbacks[text(step, "name")]
    }

    fn apply(&mut self, step: &Value) -> Value {
        let manager = self.manager.clone();
        let op = text(step, "op");
        match op {
            "get" => {
                let default = step.get("default").cloned().unwrap_or(Value::Null);
                manager.get_or(text(step, "key"), default)
            }
            "get_int" => json!(manager.get_int(
                text(step, "key"),
                step["default"].as_i64().expect("default"),
                step.get("min").and_then(Value::as_i64),
                step.get("max").and_then(Value::as_i64),
            )),
            "get_float" => float_value(manager.get_float(
                text(step, "key"),
                step["default"].as_f64().expect("default"),
                step.get("min").and_then(Value::as_f64),
                step.get("max").and_then(Value::as_f64),
            )),
            "get_bool" => json!(manager.get_bool(
                text(step, "key"),
                step["default"].as_bool().expect("default")
            )),
            "get_str" => json!(
                manager.get_str(
                    text(step, "key"),
                    text(step, "default"),
                    step.get("max_length")
                        .and_then(Value::as_u64)
                        .map(|limit| limit as usize),
                )
            ),
            "set" => unit(manager.set(
                text(step, "key"),
                step["value"].clone(),
                flag(step, "save", true),
            )),
            "update" => unit(manager.update(table(step, "updates"), flag(step, "save", true))),
            "update_section" => unit(manager.update_section(
                text(step, "section"),
                table(step, "updates"),
                flag(step, "save", true),
            )),
            "get_section" => Value::Object(manager.get_section(text(step, "section"))),
            "force_save" => unit(manager.force_save()),
            "reload" => {
                manager.reload();
                Value::Null
            }
            "shutdown" => {
                manager.shutdown();
                Value::Null
            }
            "fire_timer" => json!(self.timers.fire_next()),
            "advance" => {
                self.clock
                    .advance(step["seconds"].as_f64().expect("seconds"));
                Value::Null
            }
            "write_file" => {
                put(
                    self.root.path(),
                    self.corpus,
                    &mut self.stamp,
                    text(step, "path"),
                    step,
                );
                Value::Null
            }
            "edit_file" => self.edit_file(step),
            "delete_file" => match fs::remove_file(self.root.path().join(text(step, "path"))) {
                Ok(()) => Value::Null,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Null,
                Err(error) => io_failure(&error),
            },
            "touch" => match stamp(&mut self.stamp, &self.root.path().join(text(step, "path"))) {
                Ok(()) => Value::Null,
                Err(error) => io_failure(&error),
            },
            "register" => {
                manager.register_config_change_callback(self.callback(step).clone());
                Value::Null
            }
            "unregister" => {
                manager.unregister_config_change_callback(self.callback(step));
                Value::Null
            }
            "trigger" => {
                manager.trigger_config_change_callbacks();
                Value::Null
            }
            "start_watcher" => {
                let interval = step.get("interval").and_then(Value::as_f64).unwrap_or(2.0);
                unit(manager.start_file_watcher_with(Duration::from_secs_f64(interval), NeverPace))
            }
            "stop_watcher" => {
                manager.stop_file_watcher();
                Value::Null
            }
            "poll" => {
                let epoch = manager.cache_epoch();
                manager.poll_config_file();
                json!(manager.cache_epoch() != epoch)
            }
            "get_ns" => Value::Object(manager.get_network_security_config()),
            "set_ns" => unit(manager.set_network_security_config(
                &step["config"],
                flag(step, "save", true),
                flag(step, "trigger", true),
            )),
            "update_ns" => unit(manager.update_network_security_config(
                table(step, "updates"),
                flag(step, "save", true),
                flag(step, "trigger", true),
            )),
            "export" => Value::Object(manager.export_config(flag(step, "include_ns", false))),
            "import" => json!(manager.import_config(
                &step["data"],
                flag(step, "merge", true),
                flag(step, "save", true),
            )),
            "backup" => {
                let target = step
                    .get("path")
                    .and_then(Value::as_str)
                    .map(|relative| self.root.path().join(relative));
                match manager.backup_config(target.as_deref()) {
                    Ok(path) => json!(self.relative(&path)),
                    Err(error) => json!({"error": error_kind(&error)}),
                }
            }
            "restore" => json!(manager.restore_config(&self.root.path().join(text(step, "path")))),
            other => panic!("unknown step {other}"),
        }
    }

    fn edit_file(&mut self, step: &Value) -> Value {
        let path = self.root.path().join(text(step, "path"));
        // The recorder reads with Python's universal newlines and writes the text as it is, so
        // an edit turns every CRLF of the file into LF.
        let outcome = fs::read_to_string(&path).and_then(|old| {
            let old = old.replace("\r\n", "\n").replace('\r', "\n");
            fs::write(
                &path,
                old.replacen(text(step, "find"), text(step, "replace"), 1),
            )
        });
        match outcome.and_then(|()| stamp(&mut self.stamp, &path)) {
            Ok(()) => Value::Null,
            Err(error) => io_failure(&error),
        }
    }

    fn dump(&self) -> String {
        let mut out = String::new();
        for name in listing(self.root.path()) {
            let path: PathBuf = self.root.path().join(&name);
            if path.is_file() {
                out.push_str(&format!(
                    "--- {name}\n{}\n",
                    String::from_utf8_lossy(&fs::read(&path).unwrap_or_default())
                ));
            }
        }
        out.push_str("--- config in memory\n");
        out.push_str(&dumps_indent2(&Value::Object(self.manager.get_all())));
        out
    }
}

fn explained() -> Option<(String, usize)> {
    let wanted = std::env::var("AIIA_EXPLAIN").ok()?;
    let (name, step) = wanted.rsplit_once(':')?;
    Some((name.to_owned(), step.parse().ok()?))
}

/// Replay one scenario. Returns the first step that differs, with the fields that differ. The
/// file must have the bytes of the file of Python, not only the same meaning.
fn replay_scenario(
    corpus: &Map<String, Value>,
    scenario: &Value,
    replay: &mut Replay,
) -> Option<(usize, Vec<String>)> {
    let id = text(scenario, "id");
    let steps = scenario["steps"].as_array().expect("steps");
    let wanted = scenario["out"].as_array().expect("out");
    assert_eq!(wanted.len(), steps.len() + 1, "{id}: one result per step");
    let (mut driver, opened) = Driver::open(corpus, &scenario["setup"]);
    let mut opened = Some(opened);
    for (index, want) in wanted.iter().enumerate() {
        let (input, got) = match opened.take() {
            Some(record) => (json!("open"), record),
            None => {
                let step = &steps[index - 1];
                (step.clone(), driver.run(step))
            }
        };
        let mut differing = Vec::new();
        for (field, expected) in want.as_object().expect("a record") {
            let what = format!("{id} step {index} {field}");
            if serde_json::to_string(&got[field]).ok() != serde_json::to_string(expected).ok() {
                differing.push(field.clone());
            }
            replay.check(&what, &input, &got[field], expected);
        }
        let asked = explained().is_some_and(|(name, at)| name == id && at == index);
        if asked || (!differing.is_empty() && std::env::var_os("AIIA_SHOW_DIFFS").is_some()) {
            eprintln!(
                "=== {id} step {index}\n{input}\n{got:#}\n{}\n=== end",
                driver.dump()
            );
        }
        if !differing.is_empty() {
            driver.finish(id);
            return Some((index, differing));
        }
    }
    driver.finish(id);
    None
}

#[test]
fn manager_matches_python() {
    let data = vectors::load("config_manager").expect("load vectors");
    let corpus = data["corpus"].as_object().expect("corpus");
    VIEW.get_or_init(|| {
        OracleView::new(
            corpus["template"]["text"].as_str().expect("the template"),
            DEFAULT_CONFIG_TEMPLATE,
        )
    });
    // The watcher needs a runtime to start on. Nothing runs on it.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let _inside = runtime.enter();
    let mut replay = Replay::new();
    let mut failed = Vec::new();
    let only = std::env::var("AIIA_ONLY").ok();
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        if only
            .as_ref()
            .is_some_and(|part| !text(scenario, "id").contains(part.as_str()))
        {
            continue;
        }
        if let Some((index, fields)) = replay_scenario(corpus, scenario, &mut replay) {
            failed.push(format!(
                "{} step {index}: {}",
                text(scenario, "id"),
                fields.join(", ")
            ));
        }
    }
    if !failed.is_empty() {
        eprintln!("{} scenarios differ:\n{}", failed.len(), failed.join("\n"));
    }
    replay.finish("config_manager");
}
