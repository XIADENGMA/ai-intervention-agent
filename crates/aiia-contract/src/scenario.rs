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
    /// Wait for the server process to end by itself, and record that it did and with which exit
    /// code. For a Web UI that stops on its own, such as one started with `--exit-when-unused`.
    ExpectExit(ExpectExit),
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

fn default_exit_timeout() -> u64 {
    10_000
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
    use super::*;

    /// A scenario with these steps, loaded from a file as the harness loads one.
    fn load(steps: &str) -> Result<Scenario> {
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
            assert_eq!(load(steps).is_ok(), loads, "{steps}");
        }
    }

    #[test]
    fn an_expect_exit_step_waits_ten_seconds_unless_told_otherwise() {
        let scenario = load(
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
        assert!(load(steps).is_err());
    }

    #[test]
    fn an_expect_exit_step_refuses_a_key_it_does_not_know() {
        assert!(load(r#"[{"op": "expect_exit", "id": "a", "code": 0}]"#).is_err());
    }
}
