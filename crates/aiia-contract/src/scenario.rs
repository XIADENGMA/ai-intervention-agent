//! The scenario file format.
//!
//! A scenario is a script of HTTP steps against one fresh server. The same file drives the Python
//! oracle (recording) and the Rust server (verifying), so both see byte-identical requests.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::generate::Generate;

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

/// One field of a multipart body. A part with `base64` or `generate` is a file. Any other part is
/// a text field with `value`.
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
                    for part in r.multipart.iter().flatten() {
                        part.validate()
                            .with_context(|| format!("step {:?}", r.id))?;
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
}
