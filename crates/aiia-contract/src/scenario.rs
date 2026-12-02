//! The scenario file format.
//!
//! A scenario is a script of HTTP steps against one fresh server. The same file drives the Python
//! oracle (recording) and the Rust server (verifying), so both see byte-identical requests.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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
    /// finish before the next multiple.
    Align {
        #[serde(default = "default_align_period")]
        period_ms: u64,
    },
    /// Write bytes to a new connection and record what comes back. For what an HTTP client would
    /// refuse to send or would correct: no `Host`, a `Content-Length` that lies, a TLS hello.
    Raw(RawStep),
    /// Record the text of `config.toml` as it is now.
    ConfigFile(ConfigFileStep),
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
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
                    if r.repeat == Some(0) {
                        bail!("step {:?} repeats 0 times", r.id);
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
}
