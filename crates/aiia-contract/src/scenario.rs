//! The scenario file format.
//!
//! A scenario is a script of HTTP steps against one fresh server. The same file drives the Python
//! oracle (recording) and the Rust server (verifying), so both see byte-identical requests.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::fake_bark::Reply;
use crate::generate::Generate;

/// The text of a placeholder: `{{name}}`, with blanks allowed inside the braces.
const PLACEHOLDER: &str = r"\{\{\s*([A-Za-z0-9_]+)\s*\}\}";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Equals the file stem. Names the golden file.
    pub name: String,
    /// One line on what the scenario proves.
    #[serde(default)]
    pub about: String,
    /// Tables and keys written over `config.toml.default` before the server starts.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub config: Map<String, Value>,
    /// The exact text of `config.toml`, written instead of the template and `config`. For a file
    /// that the server cannot parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_text: Option<String>,
    /// Extra arguments after `--host 127.0.0.1 --port N --prompt ""`. A `--host` here replaces the
    /// default one. The harness still connects to `127.0.0.1`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub server_args: Vec<String>,
    /// Extra environment variables for the server process.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Start a fake Bark server before the server does, so that a push never leaves the machine.
    /// The list holds its replies, one for each request in the order of arrival. It may be empty:
    /// every push is then answered as a healthy Bark server answers.
    ///
    /// With this key, `config`, `server_args`, `env` and the steps may use four names as
    /// `{{name}}`: `bark_url` is the address of a push, `bark_host` the host and port that a
    /// `Host` header shows for it, and `bark_dead_url` and `bark_dead_host` are the same for a
    /// port where nothing listens. The step `bark_log` reads what the fake received.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark: Option<Vec<Reply>>,
    /// Numbers that may differ between runs, by JSON path. Merged with the built-in list. The key
    /// `header:NAME` (lower case) marks a response header whose value may differ: only `any` is
    /// meaningful there, and only its presence is compared.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fuzzy: BTreeMap<String, Fuzzy>,
    /// Rewrites of every text body, applied to both runs before they are compared. They hide
    /// values that follow the machine, such as the modification time in a `?v=` query.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub normalize_text: Vec<TextRewrite>,
    pub steps: Vec<Step>,
}

/// One rewrite of a text body.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextRewrite {
    /// A regular expression in the syntax of the `regex` crate.
    pub pattern: String,
    /// The replacement. `$1` and `${name}` insert a group. Write `$$` for a dollar sign.
    pub replace: String,
}

/// How a step decodes the body of a compressed response before the body is stored.
///
/// The stored headers keep `Content-Encoding`, so a wrong encoding still shows as a header
/// difference. A named codec decodes only a body that carries that encoding. `Auto` follows the
/// header. A body without a known encoding is stored as it came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decode {
    Auto,
    Gzip,
    Deflate,
    Br,
    Zstd,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
// A scenario holds a handful of steps; boxing the request would only add a layer.
#[allow(clippy::large_enum_variant)]
pub enum Step {
    Request(RequestStep),
    /// Open an SSE stream and keep reading it in the background.
    SseOpen(SseOpen),
    /// Wait for events on an open stream, then record them.
    SseCollect(SseCollect),
    /// Pause, for example to cross a rate-limit window.
    Sleep {
        ms: u64,
    },
    /// Wait until the clock has just passed a multiple of `period_ms`. A fixed-window rate limiter
    /// starts a new window on such a multiple, so the steps that follow share one window when they
    /// finish before the next multiple. The default is one second, which suits a limit per second.
    /// A scenario that counts against a limit per minute starts with `period_ms: 60000`: with one
    /// second only, a clock that crosses a minute at a later step moves the calls that follow into a
    /// new window (`notify_settings_rate_limits` failed that way).
    Align {
        #[serde(default = "default_align_period")]
        period_ms: u64,
    },
    /// Write bytes to a new connection and record what comes back. For what an HTTP client would
    /// refuse to send or would correct: no `Host`, a `Content-Length` that lies, a TLS hello.
    Raw(RawStep),
    /// Wait for the server process to end by itself, and record that it did and with which exit
    /// code. For a Web UI that stops on its own, such as one started with `--exit-when-unused`.
    ExpectExit(ExpectExit),
    /// Record what the fake Bark server of the scenario has received. See `Scenario::bark`.
    BarkLog(BarkLog),
    /// Record the text of `config.toml` as it is now.
    ConfigFile(ConfigFileStep),
}

/// A look into the log of the fake Bark server. The record is an exchange with the method `BARK`
/// and a JSON body: `requests` lists every push in the order of arrival, and `timed_out` says
/// whether fewer than the awaited number had come when the wait ended.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BarkLog {
    pub id: String,
    /// Wait until this many pushes have arrived. A server that sends from a background task
    /// answers its caller first, so a step that expects a push waits for it here. Use `0` for a
    /// scenario that expects none, and put a `sleep` in front so that a late push is seen.
    pub requests: usize,
    /// Stop waiting after this long.
    #[serde(default = "default_bark_timeout")]
    pub timeout_ms: u64,
}

/// The server writes a change of the config after a pause, so a step that reads the file after a
/// request comes after a `sleep` that is longer than the pause.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFileStep {
    pub id: String,
    /// Keep only this table: its `[name]` line and the lines up to the next table line. The
    /// whole template is 26 KB, so a scenario that reads the file often names the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestStep {
    pub id: String,
    #[serde(default = "default_method")]
    pub method: String,
    /// Path and query. `{{name}}` inserts a captured value or a built-in (`port`, `base_url`).
    pub path: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multipart: Option<Vec<Part>>,
    /// Raw body, sent as is. Set `Content-Type` in `headers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
    /// Send the same request this many times, one after the other. Recorded as `id#0`, `id#1`, ...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<u32>,
    /// With `repeat`: write down only the last this many rounds. The earlier ones are sent and
    /// not stored. A step that counts requests, such as one that runs into a rate limit, keeps
    /// its golden file small this way. The rounds at the end still pin where the count turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_last: Option<u32>,
    /// `name -> "$.json.path"` or `"header:Name"`. Read from the last response of the step.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capture: BTreeMap<String, String>,
    /// Decompress the response body before it is stored, so a golden file holds readable text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decode: Option<Decode>,
}

/// Bytes for one new connection. Set `Connection: close` in a request, or the server may keep the
/// connection open until `timeout_ms` has passed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawStep {
    pub id: String,
    /// The bytes as text. `{{name}}` inserts a captured value or a built-in. Write line ends as
    /// `\r\n`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The bytes, when they are not text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
    /// Stop waiting for the server after this long. A complete answer or a closed connection ends
    /// the wait sooner.
    #[serde(default = "default_raw_timeout")]
    pub timeout_ms: u64,
}

/// One field of a multipart body. A part with `base64` or `generate` is a file. Any other part is
/// a text field with `value`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectExit {
    pub id: String,
    /// Stop waiting after this long. A process that still runs by then fails the scenario.
    #[serde(default = "default_exit_timeout")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The file contents, when they are short enough to write down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
    /// The file contents, built by the harness. For files that are too big to write down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate: Option<Generate>,
}

impl Part {
    /// The bytes of a file part, or `None` for a text field.
    ///
    /// # Errors
    /// When `base64` is not base64, or `generate` cannot build the file.
    pub fn file_bytes(&self) -> Result<Option<Vec<u8>>> {
        match (&self.base64, self.generate) {
            (Some(text), _) => {
                let bytes = B64.decode(text).context("decode multipart base64")?;
                Ok(Some(bytes))
            }
            (None, Some(spec)) => {
                let bytes = spec
                    .build()
                    .with_context(|| format!("generate the file of part {:?}", self.name))?;
                Ok(Some(bytes))
            }
            (None, None) => Ok(None),
        }
    }

    /// A part has one source of contents at most.
    pub(crate) fn validate(&self) -> Result<()> {
        let sources = [
            self.value.is_some(),
            self.base64.is_some(),
            self.generate.is_some(),
        ];
        if sources.iter().filter(|set| **set).count() > 1 {
            bail!(
                "part {:?} sets more than one of value, base64 and generate",
                self.name
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SseOpen {
    pub id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SseCollect {
    pub id: String,
    /// The `id` of the `sse_open` step.
    pub stream: String,
    /// Stop as soon as this many events (comments excluded) have arrived.
    pub events: usize,
    /// Give up after this long. The recorded result then says `timed_out`.
    #[serde(default = "default_collect_timeout")]
    pub timeout_ms: u64,
}

/// How a number at a JSON path may differ between two runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fuzzy {
    /// Any number.
    Any,
    /// Within this distance of the recorded number.
    Abs(f64),
}

fn default_method() -> String {
    "GET".to_owned()
}

fn default_collect_timeout() -> u64 {
    5_000
}

fn default_raw_timeout() -> u64 {
    2_000
}

fn default_align_period() -> u64 {
    1_000
}

fn default_exit_timeout() -> u64 {
    10_000
}

fn default_bark_timeout() -> u64 {
    5_000
}

impl Scenario {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read scenario {}", path.display()))?;
        let scenario: Scenario = serde_json::from_str(&text)
            .with_context(|| format!("parse scenario {}", path.display()))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if scenario.name != stem {
            bail!(
                "scenario name {:?} must equal its file stem {:?} ({})",
                scenario.name,
                stem,
                path.display()
            );
        }
        scenario.validate()?;
        Ok(scenario)
    }

    /// The text rewrites, compiled. Loading a scenario has proved that every pattern compiles.
    ///
    /// # Panics
    /// When a scenario built in code, never loaded, holds a pattern that does not compile.
    pub fn text_rewrites(&self) -> Vec<(regex::Regex, &str)> {
        self.normalize_text
            .iter()
            .map(|r| {
                let re = regex::Regex::new(&r.pattern).expect("normalize_text pattern compiles");
                (re, r.replace.as_str())
            })
            .collect()
    }

    /// A copy in which `{{name}}` stands for its value in `vars` wherever the server reads the
    /// scenario before it runs: in the texts of `config`, in `server_args` and in `env`. A name
    /// that `vars` does not hold stays as written, because the port of the server is not known
    /// yet. The steps are not touched: the runner fills them in as it goes.
    pub fn with_start_vars(&self, vars: &BTreeMap<String, String>) -> Scenario {
        let placeholder = Regex::new(PLACEHOLDER).expect("the placeholder pattern compiles");
        let fill = |text: &str| -> String {
            placeholder
                .replace_all(text, |caps: &Captures<'_>| match vars.get(&caps[1]) {
                    Some(value) => value.clone(),
                    None => caps[0].to_owned(),
                })
                .into_owned()
        };
        let mut filled = self.clone();
        filled.config = self
            .config
            .iter()
            .map(|(key, value)| (key.clone(), fill_json(value, &fill)))
            .collect();
        filled.server_args = self.server_args.iter().map(|arg| fill(arg)).collect();
        filled.env = self
            .env
            .iter()
            .map(|(name, value)| (name.clone(), fill(value)))
            .collect();
        filled
    }

    fn validate(&self) -> Result<()> {
        for rewrite in &self.normalize_text {
            regex::Regex::new(&rewrite.pattern)
                .with_context(|| format!("normalize_text pattern {:?}", rewrite.pattern))?;
        }
        if self.config_text.is_some() && !self.config.is_empty() {
            bail!("config_text replaces the template, so it cannot come with config");
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut open_streams = std::collections::BTreeSet::new();
        for step in &self.steps {
            let id = match step {
                Step::Request(r) => {
                    let bodies = [
                        r.json.is_some(),
                        r.form.is_some(),
                        r.multipart.is_some(),
                        r.text.is_some(),
                        r.base64.is_some(),
                    ];
                    if bodies.iter().filter(|b| **b).count() > 1 {
                        bail!("step {:?} sets more than one body kind", r.id);
                    }
                    for part in r.multipart.iter().flatten() {
                        part.validate()
                            .with_context(|| format!("step {:?}", r.id))?;
                    }
                    if r.repeat == Some(0) {
                        bail!("step {:?} repeats 0 times", r.id);
                    }
                    if r.keep_last.is_some() && (r.repeat.is_none() || r.keep_last == Some(0)) {
                        bail!(
                            "step {:?} needs a repeat and a keep_last of at least 1",
                            r.id
                        );
                    }
                    Some(r.id.as_str())
                }
                Step::SseOpen(o) => {
                    open_streams.insert(o.id.as_str());
                    Some(o.id.as_str())
                }
                Step::SseCollect(c) => {
                    if !open_streams.contains(c.stream.as_str()) {
                        bail!(
                            "step {:?} reads stream {:?} that is not open yet",
                            c.id,
                            c.stream
                        );
                    }
                    Some(c.id.as_str())
                }
                Step::Raw(r) => {
                    if r.text.is_some() == r.base64.is_some() {
                        bail!("step {:?} needs exactly one of text and base64", r.id);
                    }
                    Some(r.id.as_str())
                }
                Step::ExpectExit(e) => Some(e.id.as_str()),
                Step::BarkLog(log) => {
                    if self.bark.is_none() {
                        bail!(
                            "step {:?} reads the Bark log, and the scenario starts no fake Bark server",
                            log.id
                        );
                    }
                    Some(log.id.as_str())
                }
                Step::ConfigFile(c) => Some(c.id.as_str()),
                Step::Sleep { .. } => None,
                Step::Align { period_ms } => {
                    if *period_ms == 0 {
                        bail!("an align step needs a period of at least 1 ms");
                    }
                    None
                }
            };
            if let Some(id) = id
                && !ids.insert(id)
            {
                bail!("step id {id:?} is used twice");
            }
        }
        Ok(())
    }
}

/// `value` with `fill` applied to every text in it. Keys stay as they are.
fn fill_json(value: &Value, fill: &dyn Fn(&str) -> String) -> Value {
    match value {
        Value::String(text) => Value::String(fill(text)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| fill_json(item, fill)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), fill_json(item, fill)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Every scenario file under `dir`, sorted by name.
pub fn load_all(dir: &Path) -> Result<Vec<Scenario>> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("read scenario dir {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    paths.iter().map(|p| Scenario::load(p)).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn scenario(extra: Value, steps: Value) -> Scenario {
        let mut base = json!({"name": "t", "steps": steps});
        if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), extra) {
            base.extend(extra);
        }
        serde_json::from_value(base).expect("a scenario")
    }

    fn vars() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("bark_url".to_owned(), "http://127.0.0.1:9/push".to_owned()),
            ("bark_host".to_owned(), "127.0.0.1:9".to_owned()),
        ])
    }

    #[test]
    fn a_scenario_may_start_a_fake_bark_server_and_read_its_log() {
        let scenario = scenario(
            json!({"bark": [{"status": 500}, {"abort": true}]}),
            json!([{"op": "bark_log", "id": "pushes", "requests": 2}]),
        );
        scenario.validate().expect("a valid scenario");
        let replies = scenario.bark.as_deref().expect("the replies");
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0].status, 500);
        assert!(replies[1].abort);
        let Step::BarkLog(log) = &scenario.steps[0] else {
            panic!("not a Bark log step");
        };
        assert_eq!((log.requests, log.timeout_ms), (2, 5_000));
    }

    #[test]
    fn an_empty_list_of_replies_still_starts_the_fake() {
        let scenario = scenario(json!({"bark": []}), json!([]));
        assert_eq!(scenario.bark.as_deref(), Some(&[][..]));
    }

    #[test]
    fn a_bark_log_needs_the_fake_server() {
        let scenario = scenario(
            json!({}),
            json!([{"op": "bark_log", "id": "pushes", "requests": 1}]),
        );
        let error = scenario.validate().expect_err("no fake server");
        assert!(
            error.to_string().contains("starts no fake Bark server"),
            "{error}"
        );
    }

    #[test]
    fn the_id_of_a_bark_log_is_used_once() {
        let scenario = scenario(
            json!({"bark": []}),
            json!([
                {"op": "bark_log", "id": "pushes", "requests": 0},
                {"op": "bark_log", "id": "pushes", "requests": 0},
            ]),
        );
        assert!(scenario.validate().is_err());
    }

    #[test]
    fn the_start_values_fill_the_config_the_arguments_and_the_environment() {
        let scenario = scenario(
            json!({
                "config": {"notification": {"bark_url": "{{bark_url}}", "bark_timeout": 3, "tags": ["{{ bark_host }}"]}},
                "server_args": ["--note", "{{bark_host}}"],
                "env": {"PUSH": "x-{{bark_url}}-y"},
            }),
            json!([]),
        );
        let filled = scenario.with_start_vars(&vars());
        assert_eq!(
            Value::Object(filled.config),
            json!({"notification": {"bark_url": "http://127.0.0.1:9/push", "bark_timeout": 3, "tags": ["127.0.0.1:9"]}})
        );
        assert_eq!(filled.server_args, ["--note", "127.0.0.1:9"]);
        assert_eq!(filled.env["PUSH"], "x-http://127.0.0.1:9/push-y");
    }

    #[test]
    fn a_name_that_is_not_a_start_value_stays_for_the_runner() {
        let scenario = scenario(
            json!({"config": {"web_ui": {"note": "{{port}} and {{bark_host}}"}}}),
            json!([{"op": "request", "id": "r", "path": "/{{bark_url}}"}]),
        );
        let filled = scenario.with_start_vars(&vars());
        assert_eq!(filled.config["web_ui"]["note"], "{{port}} and 127.0.0.1:9");
        let Step::Request(request) = &filled.steps[0] else {
            panic!("not a request");
        };
        assert_eq!(request.path, "/{{bark_url}}");
    }

    fn parse(value: Value) -> Result<Scenario> {
        let scenario: Scenario = serde_json::from_value(value)?;
        scenario.validate()?;
        Ok(scenario)
    }

    #[test]
    fn a_config_file_step_reads_back_with_or_without_a_table() {
        let scenario = parse(json!({
            "name": "x",
            "steps": [
                {"op": "config_file", "id": "whole"},
                {"op": "config_file", "id": "part", "section": "feedback"},
            ],
        }))
        .expect("a valid scenario");
        let sections: Vec<_> = scenario
            .steps
            .iter()
            .map(|step| match step {
                Step::ConfigFile(file) => file.section.clone(),
                other => panic!("not a config_file step: {other:?}"),
            })
            .collect();
        assert_eq!(sections, [None, Some("feedback".to_owned())]);
    }

    #[test]
    fn a_config_file_step_cannot_reuse_an_id() {
        let steps = json!([
            {"op": "request", "id": "same", "path": "/api/health"},
            {"op": "config_file", "id": "same"},
        ]);
        assert!(parse(json!({"name": "x", "steps": steps})).is_err());
    }

    #[test]
    fn config_text_takes_the_place_of_the_overlay() {
        let text = json!({"name": "x", "config_text": "not toml", "steps": []});
        assert_eq!(
            parse(text).expect("text alone").config_text.as_deref(),
            Some("not toml")
        );
        let both = json!({
            "name": "x",
            "config_text": "not toml",
            "config": {"web_ui": {"port": 1}},
            "steps": [],
        });
        assert!(parse(both).is_err());
    }

    fn load(name: &str, parts: &str) -> Result<Scenario> {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join(format!("{name}.json"));
        let text = format!(
            r#"{{"name": "{name}", "steps": [{{"op": "request", "id": "upload", "method": "POST", "path": "/up", "multipart": {parts}}}]}}"#
        );
        std::fs::write(&path, text).expect("write scenario");
        Scenario::load(&path)
    }

    fn parts_of(scenario: &Scenario) -> &[Part] {
        match &scenario.steps[0] {
            Step::Request(r) => r.multipart.as_deref().expect("multipart body"),
            other => panic!("not a request: {other:?}"),
        }
    }

    #[test]
    fn a_generated_file_and_a_text_field_load_side_by_side() {
        let scenario = load(
            "generated",
            r#"[
                {"name": "note", "value": "hello"},
                {"name": "images", "filename": "a.png", "content_type": "image/png",
                 "generate": {"kind": "png", "size": 200}},
                {"name": "blob", "filename": "b.bin", "generate": {"kind": "bytes", "size": 7, "fill": 9}}
            ]"#,
        )
        .expect("loads");
        let parts = parts_of(&scenario);
        assert_eq!(parts[0].file_bytes().expect("text field"), None);
        let png = parts[1].file_bytes().expect("png").expect("a file");
        assert_eq!(png.len(), 200);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            parts[2].file_bytes().expect("bytes"),
            Some(vec![9; 7]),
            "fill value"
        );
    }

    #[test]
    fn a_base64_file_decodes_as_before() {
        let scenario = load(
            "inline",
            r#"[{"name": "f", "filename": "f.txt", "base64": "aGk="}]"#,
        )
        .expect("loads");
        assert_eq!(
            parts_of(&scenario)[0].file_bytes().expect("decodes"),
            Some(b"hi".to_vec())
        );
    }

    #[test]
    fn a_part_with_two_sources_is_refused() {
        let cases = [
            r#"{"name": "f", "value": "x", "base64": "aGk="}"#,
            r#"{"name": "f", "value": "x", "generate": {"kind": "bytes", "size": 1}}"#,
            r#"{"name": "f", "base64": "aGk=", "generate": {"kind": "bytes", "size": 1}}"#,
        ];
        for case in cases {
            let err = load("two_sources", &format!("[{case}]")).expect_err(case);
            assert!(
                format!("{err:#}").contains("more than one of value, base64 and generate"),
                "{case}: {err:#}"
            );
        }
    }

    #[test]
    fn a_generator_that_cannot_build_fails_when_the_file_is_asked_for() {
        let scenario = load(
            "too_small",
            r#"[{"name": "f", "filename": "f.png", "generate": {"kind": "png", "size": 10}}]"#,
        )
        .expect("loads");
        let err = parts_of(&scenario)[0].file_bytes().expect_err("too small");
        assert!(format!("{err:#}").contains("part \"f\""), "{err:#}");
    }

    #[test]
    fn an_unknown_generator_is_refused_at_load() {
        let err = load(
            "unknown",
            r#"[{"name": "f", "generate": {"kind": "gif", "size": 10}}]"#,
        )
        .expect_err("unknown kind");
        assert!(format!("{err:#}").contains("gif"), "{err:#}");
    }

    /// A scenario with these steps, loaded from a file as the harness loads one.
    fn load_steps(steps: &str) -> Result<Scenario> {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("sample.json");
        std::fs::write(&path, format!(r#"{{"name": "sample", "steps": {steps}}}"#))
            .expect("write the scenario");
        Scenario::load(&path)
    }

    #[test]
    fn keep_last_goes_with_a_repeat() {
        let cases = [
            (
                r#"[{"op": "request", "id": "a", "path": "/x", "repeat": 5, "keep_last": 2}]"#,
                true,
            ),
            (
                r#"[{"op": "request", "id": "a", "path": "/x", "keep_last": 2}]"#,
                false,
            ),
            (
                r#"[{"op": "request", "id": "a", "path": "/x", "repeat": 5, "keep_last": 0}]"#,
                false,
            ),
        ];
        for (steps, loads) in cases {
            assert_eq!(load_steps(steps).is_ok(), loads, "{steps}");
        }
    }

    #[test]
    fn an_expect_exit_step_waits_ten_seconds_unless_told_otherwise() {
        let scenario = load_steps(
            r#"[{"op": "expect_exit", "id": "a"}, {"op": "expect_exit", "id": "b", "timeout_ms": 50}]"#,
        )
        .expect("loads");
        let waits: Vec<u64> = scenario
            .steps
            .iter()
            .map(|step| match step {
                Step::ExpectExit(exit) => exit.timeout_ms,
                other => panic!("not an expect_exit step: {other:?}"),
            })
            .collect();
        assert_eq!(waits, [10_000, 50]);
    }

    #[test]
    fn an_expect_exit_step_shares_the_id_space_of_the_other_steps() {
        let steps =
            r#"[{"op": "request", "id": "a", "path": "/x"}, {"op": "expect_exit", "id": "a"}]"#;
        assert!(load_steps(steps).is_err());
    }

    #[test]
    fn an_expect_exit_step_refuses_a_key_it_does_not_know() {
        assert!(load_steps(r#"[{"op": "expect_exit", "id": "a", "code": 0}]"#).is_err());
    }

    /// The limit of ten a second counts in windows that start on a whole second, and the probe that
    /// waits for the server is a request of the same client and route. A scenario that runs into a
    /// limit with no `align` before the refused step depends on the second in which the probe fell:
    /// `webcore_cors` failed a CI run that way, and the only difference was the first refused request.
    #[test]
    fn a_scenario_that_runs_into_a_limit_aligns_the_clock_before_the_refused_step() {
        let layout = crate::Layout::discover().expect("the workspace root");
        let mut unaligned = Vec::new();
        for scenario in layout.load_scenarios(&[]).expect("the scenarios") {
            let Ok(golden) = layout.load_golden(&scenario.name) else {
                continue;
            };
            let Some(refused) = golden.exchanges.iter().find(|e| e.response.status == 429) else {
                continue;
            };
            let id = refused.step.split('#').next().unwrap_or_default();
            let Some(at) = scenario
                .steps
                .iter()
                .position(|step| matches!(step, Step::Request(request) if request.id == id))
            else {
                continue;
            };
            if !scenario.steps[..at]
                .iter()
                .any(|step| matches!(step, Step::Align { .. }))
            {
                unaligned.push(scenario.name.clone());
            }
        }
        assert!(
            unaligned.is_empty(),
            "no align before the first refused request in {unaligned:?}"
        );
    }
}
