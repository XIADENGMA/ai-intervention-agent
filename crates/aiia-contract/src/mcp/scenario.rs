//! The scenario file format for the MCP server.
//!
//! A scenario scripts one MCP server process and, usually, one Web UI. Steps send JSON-RPC
//! messages over stdio, run HTTP requests against the Web UI in between, and kill or close things.
//! The same file drives the Python server (recording) and the Rust binary (verifying).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::fake_bark::Reply;
use crate::scenario::{BarkLog, Fuzzy, Part};

/// `{{name}}` in a text, as the runner reads it.
const PLACEHOLDER: &str = r"\{\{\s*([A-Za-z0-9_]+)\s*\}\}";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpScenario {
    /// Equals the file stem and starts with `mcp_`. Names the golden file.
    pub name: String,
    /// One line on what the scenario proves.
    #[serde(default)]
    pub about: String,
    /// Tables and keys written over `config.toml.default`. Both processes read the result.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub config: Map<String, Value>,
    /// What listens on the Web UI port when the MCP server starts.
    #[serde(default)]
    pub web_ui: WebUi,
    /// Arguments for the MCP server, as on its command line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Extra environment variables for the MCP server. `{{state_dir}}` inside a value is the state
    /// directory of the run.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Files put into the state directory after the config file and before the server starts.
    /// A key is a path below the state directory. A text is written as it is, with
    /// `{{state_dir}}` and `{{port}}` filled in. `null` removes the file, so that a server starts
    /// without the config file that the harness wrote.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, Option<String>>,
    /// Files with bytes that are not text, such as images. A key is a path below the state
    /// directory, like in `files`. A value is the content in base64. They are written after the
    /// `files`, and no placeholder is filled in.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blobs: BTreeMap<String, String>,
    /// Start a fake Bark server before the Web UI and the MCP server start, so that a push never
    /// leaves the machine. The list holds its replies, one for each request in the order of
    /// arrival. It may be empty: every push is then answered as a healthy Bark server answers.
    ///
    /// With this key, `config`, `args`, `env`, `files` and the steps may use four names as
    /// `{{name}}`: `bark_url` is the address of a push, `bark_host` the host and port that a
    /// `Host` header shows for it, and `bark_dead_url` and `bark_dead_host` are the same for a
    /// port where nothing listens. The step `bark_log` reads what the fake received.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark: Option<Vec<Reply>>,
    /// What the client declares in `initialize`, and how it answers the requests of the server.
    #[serde(default, skip_serializing_if = "ScriptedClient::is_default")]
    pub client: ScriptedClient,
    /// Takes more than a few seconds. Skipped unless slow scenarios are asked for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slow: bool,
    /// Start with `initialize` and `notifications/initialized`, and leave them out of the
    /// transcript. A scenario about the handshake itself turns this off.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub handshake: bool,
    /// Numbers of HTTP answers that may differ between runs, by JSON path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fuzzy: BTreeMap<String, Fuzzy>,
    pub steps: Vec<Step>,
}

/// The client of a scenario, as far as the server can tell.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptedClient {
    /// Declare the `roots` capability in `initialize`. A server that sends `roots/list` to a
    /// client without it breaks the protocol, and the transcript then shows the request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub roots: bool,
    /// What the client does when the server sends `roots/list`. The answer goes out on the spot,
    /// whatever step the script is at, because the call that asked waits for it.
    #[serde(default, skip_serializing_if = "RootsAnswer::is_silent")]
    pub roots_answer: RootsAnswer,
}

impl ScriptedClient {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// How the client answers `roots/list`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case", deny_unknown_fields)]
pub enum RootsAnswer {
    /// No answer, ever.
    #[default]
    Silent,
    /// A result that lists these roots. `{{state_dir}}` and `{{port}}` inside a string are filled
    /// in.
    List { roots: Vec<Value> },
    /// An error answer.
    Error { code: i64, message: String },
}

impl RootsAnswer {
    pub fn is_silent(&self) -> bool {
        matches!(self, Self::Silent)
    }
}

/// What stands on the Web UI port when the MCP server starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebUi {
    /// The Python Web UI, up and healthy.
    #[default]
    Running,
    /// Nothing. The Python server then starts a Web UI of its own.
    Absent,
    /// Another program that answers HTTP with something that is not the Web UI.
    Foreign,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Write one JSON-RPC message. A request waits for its answer unless `wait` is false.
    Send(SendStep),
    /// Write a line as it is, for input that is not valid JSON.
    Raw(RawStep),
    /// Wait for the answer to an earlier request that did not wait.
    Recv(RecvStep),
    /// Wait a while, then record whatever the server wrote.
    Settle(SettleStep),
    /// Wait until the server writes a message that contains this text, then record everything
    /// up to it. This pins the script to a point of the server's work that the script cannot
    /// see over HTTP. A short pause follows, see `AwaitStep::after_ms`.
    AwaitMessage(AwaitStep),
    /// An HTTP request to the Web UI.
    Http(Box<HttpStep>),
    /// Record what the fake Bark server of the scenario has received: an exchange with the method
    /// `BARK`, as in the scenarios of the Web UI. See `McpScenario::bark`.
    BarkLog(BarkLog),
    /// Many pings in a row, recorded as counts.
    Burst(BurstStep),
    /// Kill the Web UI process.
    KillWeb(IdStep),
    /// Close the input of the MCP server and wait for it to exit.
    CloseStdin(ExitStep),
    /// Wait for the MCP server to exit on its own.
    WaitExit(ExitStep),
    /// Send a signal to the MCP server and wait for it to exit.
    Signal(SignalStep),
    /// Record what some files of the state directory are now. A server that creates, migrates or
    /// leaves alone a config file is judged by what it left on disk.
    Inspect(InspectStep),
    Sleep {
        ms: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendStep {
    pub id: String,
    /// The message. `{{name}}` inside a string inserts a captured value or a built-in.
    pub message: Value,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub wait: bool,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawStep {
    pub id: String,
    pub text: String,
    /// How long to listen after the write.
    #[serde(default = "default_settle")]
    pub settle_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecvStep {
    pub id: String,
    /// The JSON-RPC id of the request whose answer to wait for.
    pub response_to: Value,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettleStep {
    pub id: String,
    pub ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AwaitStep {
    pub id: String,
    /// Text that the awaited message holds, as the message is written on the wire.
    pub contains: String,
    /// `name -> "$.json.path"`. Read from the awaited message. The server names the task it made
    /// in such a message, which is the only reliable way to tell the task of this call from the
    /// answered ones of the calls before it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capture: BTreeMap<String, String>,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    /// A pause after the message came and before the next step. Nothing is read during it: what
    /// the server writes in the meantime is left for the next step.
    ///
    /// The server writes "Waiting for human feedback" before it starts to wait: its event stream
    /// and its first poll come after. A script that answers at once can answer before the stream
    /// is open. The change then never reaches the stream, and the server finds the answer only
    /// at its safety net of 30 s. The Python server has the same gap. On a machine that is slow
    /// for a moment it was enough to fail a scenario on the 20 s limit of its `recv`. The pause
    /// keeps the script behind the start of the wait. `0` removes it.
    #[serde(default = "default_after", skip_serializing_if = "is_default_after")]
    pub after_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdStep {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExitStep {
    pub id: String,
    #[serde(default = "default_exit_timeout")]
    pub timeout_ms: u64,
    /// Store what the process wrote to stderr. Off by default: the two servers log differently.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub record_stderr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalStep {
    pub id: String,
    /// `TERM` or `INT`.
    pub signal: String,
    #[serde(default = "default_exit_timeout")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectStep {
    pub id: String,
    /// Paths below the state directory.
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BurstStep {
    pub id: String,
    pub count: u32,
    #[serde(default = "default_burst_method")]
    pub method: String,
    /// The `params` of every message. A request of the 2026-07-28 era needs its envelope here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    /// The JSON-RPC id of the first message. The others count up from it.
    #[serde(default = "default_burst_first")]
    pub first_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpStep {
    pub id: String,
    #[serde(default = "default_method")]
    pub method: String,
    /// Path and query. `{{name}}` inserts a captured value or a built-in.
    pub path: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multipart: Option<Vec<Part>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
    /// `name -> "$.json.path"`. Read from the last response of the step.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capture: BTreeMap<String, String>,
    /// Ask again until the answer is the one that is awaited. Only the last answer is recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Until>,
    /// False for a request that only synchronizes the script with the Web UI.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub record: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Until {
    /// This path exists in the JSON answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The status is this one. Without `path` or `status` the status must be 200.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default = "default_until_timeout")]
    pub timeout_ms: u64,
}

impl Until {
    /// Is this answer the awaited one?
    pub fn is_met(&self, response: &crate::transcript::Body, status: u16) -> bool {
        let path_found = |path: &str| {
            matches!(
                response,
                crate::transcript::Body::Json { value }
                    if crate::exec::json_path(value, path).is_some()
            )
        };
        match (&self.path, self.status) {
            (None, None) => status == 200,
            (path, wanted) => {
                wanted.is_none_or(|w| status == w) && path.as_deref().is_none_or(path_found)
            }
        }
    }
}

fn yes() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

fn default_method() -> String {
    "GET".to_owned()
}

fn default_burst_method() -> String {
    "ping".to_owned()
}

fn default_burst_first() -> i64 {
    1000
}

fn default_timeout() -> u64 {
    20_000
}

fn default_exit_timeout() -> u64 {
    10_000
}

fn default_settle() -> u64 {
    500
}

fn default_after() -> u64 {
    250
}

fn is_default_after(value: &u64) -> bool {
    *value == default_after()
}

fn default_until_timeout() -> u64 {
    10_000
}

impl Step {
    /// The id that names the step in a transcript, if it has one.
    pub fn id(&self) -> Option<&str> {
        match self {
            Step::Send(s) => Some(&s.id),
            Step::Raw(s) => Some(&s.id),
            Step::Recv(s) => Some(&s.id),
            Step::Settle(s) => Some(&s.id),
            Step::AwaitMessage(s) => Some(&s.id),
            Step::Http(s) => Some(&s.id),
            Step::BarkLog(s) => Some(&s.id),
            Step::Burst(s) => Some(&s.id),
            Step::KillWeb(s) => Some(&s.id),
            Step::CloseStdin(s) | Step::WaitExit(s) => Some(&s.id),
            Step::Signal(s) => Some(&s.id),
            Step::Inspect(s) => Some(&s.id),
            Step::Sleep { .. } => None,
        }
    }
}

impl McpScenario {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read scenario {}", path.display()))?;
        let mut tree: serde_json::Value = serde_json::from_str(&text)
            .with_context(|| format!("parse scenario {}", path.display()))?;
        expand_repeats(&mut tree)
            .with_context(|| format!("expand $repeat in {}", path.display()))?;
        let scenario: McpScenario = serde_json::from_value(tree)
            .with_context(|| format!("read scenario {}", path.display()))?;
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
        if !scenario.name.starts_with("mcp_") {
            bail!("scenario name {:?} must start with mcp_", scenario.name);
        }
        scenario.validate()?;
        Ok(scenario)
    }

    /// A copy in which `{{name}}` stands for its value in `vars` wherever a process reads the
    /// scenario before it runs: in the texts of `config`, in `args`, in `env` and in `files`. A
    /// name that `vars` does not hold stays as written, because the port of the Web UI and the
    /// state directory are not known yet. The steps are not touched: the runner fills them in as
    /// it goes.
    ///
    /// # Panics
    /// Never: the placeholder pattern is a constant that compiles.
    pub fn with_start_vars(&self, vars: &BTreeMap<String, String>) -> McpScenario {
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
        filled.args = self.args.iter().map(|arg| fill(arg)).collect();
        filled.env = self
            .env
            .iter()
            .map(|(name, value)| (name.clone(), fill(value)))
            .collect();
        filled.files = self
            .files
            .iter()
            .map(|(path, text)| (path.clone(), text.as_deref().map(&fill)))
            .collect();
        filled
    }

    fn validate(&self) -> Result<()> {
        for path in self.files.keys() {
            check_state_path(path).with_context(|| format!("files entry {path:?}"))?;
        }
        for (path, content) in &self.blobs {
            check_state_path(path).with_context(|| format!("blobs entry {path:?}"))?;
            if self.files.contains_key(path) {
                bail!("blobs entry {path:?} is also a files entry");
            }
            base64::engine::general_purpose::STANDARD
                .decode(content)
                .with_context(|| format!("blobs entry {path:?} is not base64"))?;
        }
        if !self.client.roots && !self.client.roots_answer.is_silent() {
            bail!("client.roots_answer needs client.roots: a client answers only what it declared");
        }
        let mut ids = BTreeSet::new();
        for step in &self.steps {
            if let Some(id) = step.id()
                && !ids.insert(id)
            {
                bail!("step id {id:?} is used twice");
            }
            match step {
                Step::Http(h) => {
                    let bodies = [
                        h.json.is_some(),
                        h.form.is_some(),
                        h.multipart.is_some(),
                        h.text.is_some(),
                        h.base64.is_some(),
                    ];
                    if bodies.iter().filter(|b| **b).count() > 1 {
                        bail!("step {:?} sets more than one body kind", h.id);
                    }
                    for part in h.multipart.iter().flatten() {
                        part.validate()
                            .with_context(|| format!("step {:?}", h.id))?;
                    }
                }
                Step::Signal(s) if !matches!(s.signal.as_str(), "TERM" | "INT") => {
                    bail!(
                        "step {:?} names the signal {:?}, not TERM or INT",
                        s.id,
                        s.signal
                    );
                }
                Step::BarkLog(log) if self.bark.is_none() => bail!(
                    "step {:?} reads the Bark log, and the scenario starts no fake Bark server",
                    log.id
                ),
                Step::Burst(b) if b.count == 0 => bail!("step {:?} sends 0 messages", b.id),
                Step::Inspect(i) => {
                    if i.paths.is_empty() {
                        bail!("step {:?} inspects no path", i.id);
                    }
                    for path in &i.paths {
                        check_state_path(path)
                            .with_context(|| format!("step {:?} path {path:?}", i.id))?;
                    }
                }
                _ => {}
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

/// A path that stays inside the state directory: relative, and without `..`.
fn check_state_path(path: &str) -> Result<()> {
    let parsed = Path::new(path);
    if path.is_empty() || parsed.is_absolute() {
        bail!("a state path is relative and not empty");
    }
    if parsed
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        bail!("a state path has plain names only, no `.` or `..`");
    }
    Ok(())
}

/// Replace every `{"$repeat": [text, count]}` with `text` written `count` times. A scenario file
/// stays small, and the pre-commit limit on file size holds, while a step still sends a message
/// of a million characters.
fn expand_repeats(value: &mut serde_json::Value) -> Result<()> {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            if map.len() == 1
                && let Some(Value::Array(parts)) = map.get("$repeat")
            {
                let (Some(Value::String(text)), Some(Value::Number(count))) =
                    (parts.first(), parts.get(1))
                else {
                    bail!("$repeat needs [text, count]");
                };
                let Some(count) = count.as_u64().and_then(|n| usize::try_from(n).ok()) else {
                    bail!("$repeat count must be a non-negative integer");
                };
                if parts.len() != 2 || text.len().saturating_mul(count) > 64 * 1024 * 1024 {
                    bail!("$repeat takes two items and makes at most 64 MiB");
                }
                *value = Value::String(text.repeat(count));
                return Ok(());
            }
            map.values_mut().try_for_each(expand_repeats)
        }
        Value::Array(items) => items.iter_mut().try_for_each(expand_repeats),
        _ => Ok(()),
    }
}

/// Every scenario file directly under `dir`, sorted by name.
pub fn load_all(dir: &Path) -> Result<Vec<McpScenario>> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("read scenario dir {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    paths.iter().map(|p| McpScenario::load(p)).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn scenario(extra: Value) -> Result<McpScenario> {
        let mut base = json!({"name": "mcp_x", "steps": []});
        if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
            base.extend(extra.clone());
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mcp_x.json");
        std::fs::write(&path, base.to_string())?;
        McpScenario::load(&path)
    }

    #[test]
    fn a_burst_carries_the_params_it_is_given_and_none_otherwise() {
        let loaded = scenario(json!({"steps": [
            {"op": "burst", "id": "plain", "count": 3},
            {
                "op": "burst", "id": "enveloped", "count": 2,
                "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}},
            },
        ]}))
        .expect("a valid scenario");
        let params: Vec<Option<Value>> = loaded
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Burst(burst) => Some(burst.params.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            params,
            [
                None,
                Some(json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}})),
            ]
        );
    }

    #[test]
    fn files_and_inspect_steps_read_back() {
        let loaded = scenario(json!({
            "files": {"config.toml": null, "dir/config.jsonc": "{}\n"},
            "steps": [{"op": "inspect", "id": "look", "paths": ["config.toml"]}],
        }))
        .expect("a valid scenario");
        assert_eq!(loaded.files["config.toml"], None);
        assert_eq!(loaded.files["dir/config.jsonc"].as_deref(), Some("{}\n"));
        assert_eq!(loaded.steps[0].id(), Some("look"));
    }

    #[test]
    fn a_client_reads_back_with_the_answer_it_gives_to_roots_list() {
        let silent = scenario(json!({"client": {"roots": true}})).expect("a valid scenario");
        assert!(silent.client.roots);
        assert_eq!(silent.client.roots_answer, RootsAnswer::Silent);

        let listed = scenario(json!({"client": {
            "roots": true,
            "roots_answer": {"how": "list", "roots": [{"uri": "file://{{state_dir}}/work"}]},
        }}))
        .expect("a valid scenario");
        assert_eq!(
            listed.client.roots_answer,
            RootsAnswer::List {
                roots: vec![json!({"uri": "file://{{state_dir}}/work"})]
            }
        );

        let failing = scenario(json!({"client": {
            "roots": true,
            "roots_answer": {"how": "error", "code": -32601, "message": "no"},
        }}))
        .expect("a valid scenario");
        assert_eq!(
            failing.client.roots_answer,
            RootsAnswer::Error {
                code: -32601,
                message: "no".to_owned()
            }
        );

        let plain = scenario(json!({})).expect("a valid scenario");
        assert!(plain.client.is_default());
    }

    #[test]
    fn a_client_without_roots_has_nothing_to_answer() {
        let refused = scenario(json!({"client": {
            "roots_answer": {"how": "error", "code": 1, "message": "x"},
        }}));
        assert!(refused.is_err());
        assert!(scenario(json!({"client": {"roots": true, "colour": "red"}})).is_err());
    }

    #[test]
    fn blobs_are_base64_below_the_state_directory_and_not_files_too() {
        let loaded =
            scenario(json!({"blobs": {"tmp/a.png": "iVBORw0KGgo="}})).expect("a valid scenario");
        assert_eq!(loaded.blobs["tmp/a.png"], "iVBORw0KGgo=");
        assert!(scenario(json!({"blobs": {"tmp/a.png": "not base64!"}})).is_err());
        assert!(scenario(json!({"blobs": {"../a.png": "iVBORw0KGgo="}})).is_err());
        assert!(
            scenario(json!({
                "files": {"tmp/a.png": "text"},
                "blobs": {"tmp/a.png": "iVBORw0KGgo="},
            }))
            .is_err()
        );
    }

    #[test]
    fn a_path_that_leaves_the_state_directory_is_refused() {
        for bad in ["", "/etc/passwd", "../x", "a/../../x", "./x"] {
            assert!(
                scenario(json!({"files": {bad: "x"}})).is_err(),
                "files key {bad:?}"
            );
            assert!(
                scenario(json!({"steps": [{"op": "inspect", "id": "i", "paths": [bad]}]})).is_err(),
                "inspect path {bad:?}"
            );
        }
        assert!(scenario(json!({"steps": [{"op": "inspect", "id": "i", "paths": []}]})).is_err());
    }

    #[test]
    fn a_scenario_may_start_a_fake_bark_server_and_read_its_log() {
        let loaded = scenario(json!({
            "bark": [{"status": 500}, {"abort": true}],
            "steps": [{"op": "bark_log", "id": "pushes", "requests": 2}],
        }))
        .expect("a valid scenario");
        let replies = loaded.bark.as_deref().expect("the replies");
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0].status, 500);
        assert!(replies[1].abort);
        let Step::BarkLog(log) = &loaded.steps[0] else {
            panic!("not a Bark log step");
        };
        assert_eq!((log.requests, log.timeout_ms), (2, 5_000));
        assert_eq!(loaded.steps[0].id(), Some("pushes"));
    }

    #[test]
    fn an_empty_list_of_replies_still_starts_the_fake() {
        let loaded = scenario(json!({"bark": []})).expect("a valid scenario");
        assert_eq!(loaded.bark.as_deref(), Some(&[][..]));
        assert!(scenario(json!({})).expect("valid").bark.is_none());
    }

    #[test]
    fn a_bark_log_needs_the_fake_server_and_an_id_of_its_own() {
        let error = scenario(json!({
            "steps": [{"op": "bark_log", "id": "pushes", "requests": 1}],
        }))
        .expect_err("no fake server");
        assert!(
            error.to_string().contains("starts no fake Bark server"),
            "{error}"
        );
        assert!(
            scenario(json!({
                "bark": [],
                "steps": [
                    {"op": "bark_log", "id": "pushes", "requests": 0},
                    {"op": "bark_log", "id": "pushes", "requests": 0},
                ],
            }))
            .is_err()
        );
    }

    #[test]
    fn the_start_values_fill_what_the_processes_read_and_leave_the_rest() {
        let loaded = scenario(json!({
            "bark": [],
            "config": {"notification": {"bark_url": "{{bark_url}}", "bark_timeout": 3, "tags": ["{{ bark_host }}"]}},
            "args": ["--note", "{{bark_host}}"],
            "env": {"PUSH": "x-{{bark_url}}-y", "WHERE": "{{state_dir}}"},
            "files": {"a.txt": "{{bark_url}} {{port}}", "b.txt": null},
            "steps": [{"op": "http", "id": "h", "path": "/{{bark_url}}"}],
        }))
        .expect("a valid scenario");
        let vars = BTreeMap::from([
            ("bark_url".to_owned(), "http://127.0.0.1:9/push".to_owned()),
            ("bark_host".to_owned(), "127.0.0.1:9".to_owned()),
        ]);

        let filled = loaded.with_start_vars(&vars);

        assert_eq!(
            Value::Object(filled.config),
            json!({"notification": {"bark_url": "http://127.0.0.1:9/push", "bark_timeout": 3, "tags": ["127.0.0.1:9"]}})
        );
        assert_eq!(filled.args, ["--note", "127.0.0.1:9"]);
        assert_eq!(filled.env["PUSH"], "x-http://127.0.0.1:9/push-y");
        // The state directory and the port of the Web UI are not known yet.
        assert_eq!(filled.env["WHERE"], "{{state_dir}}");
        assert_eq!(
            filled.files["a.txt"].as_deref(),
            Some("http://127.0.0.1:9/push {{port}}")
        );
        assert_eq!(filled.files["b.txt"], None);
        let Step::Http(step) = &filled.steps[0] else {
            panic!("not an HTTP step");
        };
        assert_eq!(step.path, "/{{bark_url}}", "the runner fills the steps");
    }
}
