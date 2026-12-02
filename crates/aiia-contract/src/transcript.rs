//! What a run leaves behind: every request sent and every response received.
//!
//! A golden file is a transcript recorded from the Python oracle. A verification run produces a
//! second transcript from the Rust server. The comparison normalizes both, then diffs them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transcript {
    pub scenario: String,
    /// Free text: which program produced this transcript.
    pub recorded_with: String,
    /// Empty in a normalized transcript: the placeholders have replaced these values.
    #[serde(default, skip_serializing_if = "Context::is_empty")]
    pub context: Context,
    pub exchanges: Vec<Exchange>,
    /// Set when the run stopped before the last step, with the reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aborted: Option<String>,
}

/// Values of the run that the normalizer replaces by placeholders.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Context {
    pub base_url: String,
    pub port: u16,
    pub state_dir: String,
    /// Values captured by `capture` entries.
    pub vars: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exchange {
    pub step: String,
    pub request: SentRequest,
    pub response: Response,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentRequest {
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub status: u16,
    /// In wire order. A header that appears twice appears twice here.
    /// Stored as `"name: value"` lines to keep golden files short.
    #[serde(with = "header_lines")]
    pub headers: Vec<(String, String)>,
    pub body: Body,
}

mod header_lines {
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(
        headers: &[(String, String)],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let lines: Vec<String> = headers.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        lines.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<(String, String)>, D::Error> {
        Vec::<String>::deserialize(deserializer)?
            .into_iter()
            .map(|line| {
                line.split_once(": ")
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .ok_or_else(|| D::Error::custom(format!("bad header line {line:?}")))
            })
            .collect()
    }
}

impl Context {
    pub fn is_empty(&self) -> bool {
        self.port == 0
            && self.base_url.is_empty()
            && self.state_dir.is_empty()
            && self.vars.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    Empty,
    Json {
        value: Value,
    },
    Text {
        text: String,
    },
    /// Binary or large body: length and SHA-256 stand in for the bytes.
    Digest {
        len: usize,
        sha256: String,
    },
    Sse {
        events: Vec<SseEvent>,
        timed_out: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SseEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// JSON when the data parses as JSON, else the raw string.
    pub data: Value,
}

impl Response {
    /// All values of a header, case-insensitive on the name.
    pub fn header_values(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }
}
